//! Automations at work (core/auto.rs): when a trigger goes off and the conditions are met, the actions are done one
//! after the other. Their page in Settings is in autoedit.rs.

use crate::app::autoedit::Editor;
use crate::app::board::Bay;
use crate::app::notes::{self, Card, Then};
use crate::app::state::App;
use crate::app::ui::PAGE_AUTO;
use crate::app::{pc, sys, tray};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use windowsill::core::auto::{Again, Join, Part, Rule, Section};
use windowsill::core::button::is_button;
use windowsill::core::choose::{World, TOGGLE};
use windowsill::core::follow::{Follow, Key, Now, Watch};
use windowsill::core::keep::{self, Kept};
use windowsill::core::patch::Run;
use windowsill::core::pc::{is_own, MediaKey, PcAction, Plan, SoundUse, Wish};
use windowsill::core::picture::{Levels, Way, STANDARD};
use windowsill::core::protocol::Device;
use windowsill::core::run::{Next, Walk};

/// A device that says nothing for this long is not waited for.
const ANSWER_MS: u64 = 8000;
/// So long a step waits for Home Assistant: right after the start, and later on.
const EARLY_MS: u64 = 120_000;
const LATE_MS: u64 = 10_000;
/// Windows changes over to another sound device, before its volume is looked at.
const SOUND_MS: u64 = 1200;
/// So long "Unlock the front door?" waits for a click.
const YES_MS: u64 = 5 * 60_000;
/// Nothing was looked at for so long: the PC slept.
const SLEPT_MS: u64 = 20_000;
/// One that starts more often than this within a minute is turned off.
const MOST_STARTS: usize = 20;
/// So many wait for their turn at most.
const MOST_WAIT: usize = 10;
/// The number of the one that is tried out.
pub const TRY: u32 = 0;

#[derive(Debug, Clone, PartialEq)]
enum Waits {
    Nothing,
    Until(u64),
    /// For Home Assistant, until then.
    Home(u64),
    /// For the answer to this request.
    Answer(u64, u64),
    /// For this PC to have done it.
    Here(i64, u64),
    /// For one of the user's buttons.
    Button(String),
    Yes(u64),
    /// For one of the triggers in this step, until then.
    Trigger(u64),
    /// For all that goes on at the same time.
    Same,
}

/// An automation that runs, or a part of it that does so at the same time as others.
struct Job {
    id: u32,
    /// Its own number, that of the one it is a part of (0: none), and that of the first of them.
    key: u64,
    of: u64,
    turn: u64,
    /// Nothing has really started it.
    tried: bool,
    /// The trigger that started it.
    by: u32,
    title: String,
    walk: Walk,
    /// What is being done.
    step: Option<Part>,
    waits: Waits,
    /// The user has said yes to it.
    yes: bool,
    failed: Vec<String>,
    /// Its number in what ran. 0: it is not noted.
    run: u64,
    /// It ends everything that belongs to it.
    stops: bool,
}

/// What an automation remembers until it puts it back.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Held {
    kept: Vec<Kept>,
    /// The pictures it has set through Windows since then: those go when the app ends.
    windows: Vec<Part>,
}

#[derive(Default)]
pub struct Autos {
    follow: Follow,
    jobs: Vec<Job>,
    /// The number the last of them was given.
    last_job: u64,
    /// When each started within the last minute.
    starts: HashMap<u32, Vec<u64>>,
    held: BTreeMap<u32, Held>,
    /// What went wrong the last time.
    pub results: HashMap<u32, String>,
    /// When each was triggered the last time, in seconds of UTC.
    pub last: HashMap<u32, i64>,
    /// What ran, the newest first.
    pub runs: Vec<Run>,
    pub bay: Bay,
    token: i64,
    started: bool,
    /// When it was looked at the last time.
    looked: u64,
    /// It was looked at whether the user has just signed in.
    signed: bool,
    pub editor: Editor,
    /// Test hook: instead of what this PC says.
    pretend: Option<Pretend>,
}

#[derive(Debug, Clone, Default)]
struct Pretend {
    locked: bool,
    idle: u64,
    full: bool,
    front: Option<String>,
    programs: Vec<String>,
}

fn file() -> std::path::PathBuf {
    sys::data_dir().join("automations.json")
}

fn last_file() -> std::path::PathBuf {
    sys::data_dir().join("automations-last.json")
}

fn runs_file() -> std::path::PathBuf {
    sys::data_dir().join("automations-runs.json")
}

/// How long a wait for a trigger is at most.
fn await_ms(p: &Part) -> u64 {
    p.number.unwrap_or(10.0).clamp(1.0, 600.0) as u64 * 60_000
}

impl Autos {
    /// Whether one of them waits for a while now.
    pub fn jobs_wait(&self) -> bool {
        self.jobs.iter().any(|j| j.id != TRY && matches!(j.waits, Waits::Until(_) | Waits::Trigger(_)))
    }
}

enum Did {
    Done,
    Wait(Waits),
    Failed(String),
}

impl App {
    pub(super) fn needs_programs(&self) -> bool {
        self.settings.rules.iter().any(|r| r.on && r.needs_programs()) || self.settings_open() && self.settings_win.as_ref().is_some_and(|w| w.get_page() == PAGE_AUTO)
    }

    pub(super) fn has_autos(&self) -> bool {
        self.settings.rules.iter().any(|r| r.on) || !self.auto.jobs.is_empty()
    }

    /// What there is to choose from.
    pub(super) fn world(&self) -> World {
        let none = Default::default();
        let f = self.facts.as_deref().unwrap_or(&none);
        let mut devices = vec![];
        for (room, all) in self.by_room() {
            for (id, d) in all.into_iter().filter(|(id, _)| !is_own(id) && !is_button(id)) {
                let name = self.name_of(&id, &d);
                let label = if name.to_lowercase().starts_with(&room.to_lowercase()) { name } else { format!("{name} ({room})") };
                devices.push((id, label, d));
            }
        }
        World {
            programs: self.auto.pretend.as_ref().map_or(f.programs.clone(), |p| p.programs.clone()),
            screens: f.screens.clone(),
            presets: self.settings.presets.clone(),
            sound: f.sound.clone().unwrap_or_default(),
            devices,
            buttons: self.settings.buttons.iter().map(|b| (b.id.clone(), b.title().to_string())).collect(),
            twelve: sys::twelve_hours(),
            ..Default::default()
        }
    }

    // ---------------------------------------------------------------- what starts them

    pub(super) fn auto_tick(&mut self, now: u64) {
        self.end_preview();
        let looked = std::mem::replace(&mut self.auto.looked, now);
        if looked > 0 && now > looked + SLEPT_MS {
            self.auto_slept(looked, now);
        }
        if !self.auto.started && self.facts.is_some() {
            self.auto.started = true;
            self.resume_autos();
        }
        if self.auto.started && self.has_autos() {
            let signed_in = self.auto.just_signed_in(now, self.started);
            let waiting: Vec<(Key, Vec<Part>)> =
                self.auto.jobs.iter().filter(|j| matches!(j.waits, Waits::Trigger(_))).filter_map(|j| j.step.as_ref().map(|p| ((j.id, p.no), p.when.clone()))).collect();
            let news = self.with_now(signed_in, |f, rules, now| {
                let all: Vec<Watch> = rules
                    .iter()
                    .filter(|r| r.on && r.gap().is_none())
                    .map(|r| ((r.id, 0), r.joined(), &r.when[..]))
                    .chain(waiting.iter().map(|w| (w.0, Join::Any, &w.1[..])))
                    .collect();
                f.look(&all, now)
            });
            for ((id, waits), by) in news.unwrap_or_default() {
                if waits == 0 {
                    self.auto_triggered(id, by, false);
                } else if let Some(j) = self.auto.jobs.iter_mut().find(|j| j.id == id && matches!(j.waits, Waits::Trigger(_)) && j.step.as_ref().is_some_and(|p| p.no == waits)) {
                    j.waits = Waits::Until(0);
                }
            }
        }
        self.auto_work(now);
    }

    pub(super) fn with_now<T>(&mut self, signed_in: bool, what: impl FnOnce(&mut Follow, &[Rule], &Now) -> T) -> Option<T> {
        let mut follow = std::mem::take(&mut self.auto.follow);
        let out = self.facts.as_deref().map(|f| {
            // (what Home Assistant said before the connection broke off may no longer be so)
            let device = |id: &str| if self.is_online() { self.home.device(id) } else { None };
            let p = self.auto.pretend.as_ref();
            let programs = match p {
                Some(p) => Some((p.front.as_deref(), &p.programs[..])),
                None => f.looked.then_some((f.program.as_deref(), &f.programs[..])),
            };
            let now = Now {
                time: chrono::Local::now().naive_local(),
                ms: sys::mono_ms(),
                locked: p.map_or(f.locked, |p| Some(p.locked)),
                idle: p.map_or(f.idle, |p| Some(p.idle)),
                full: p.map_or(f.full_screen, |p| Some(p.full)),
                programs,
                sound: f.sound.as_ref(),
                signed_in,
                device: &device,
            };
            what(&mut follow, &self.settings.rules, &now)
        });
        self.auto.follow = follow;
        out
    }

    fn auto_met(&mut self, ifs: &[Part], by: u32) -> bool {
        self.with_now(false, |f, _, now| f.met(ifs, by, now)) == Some(true)
    }

    /// The PC slept from then until now. What was to come after a wait that ended meanwhile is not done hours later.
    fn auto_slept(&mut self, from: u64, now: u64) {
        let late = |j: &Job| {
            matches!(j.waits, Waits::Until(t) | Waits::Trigger(t) if (from..=now).contains(&t)) && j.step.as_ref().is_some_and(|p| matches!(p.kind.as_str(), "wait" | "await"))
        };
        let (gone, rest): (Vec<Job>, Vec<Job>) = std::mem::take(&mut self.auto.jobs).into_iter().partition(late);
        self.auto.jobs = rest;
        for j in gone {
            log::info!("automation {}: a wait ended while the PC slept, so it goes no further", j.id);
            self.run_note(j.run, "The PC slept during a wait, so what comes after it was not done", j.step.as_ref().map(|p| p.no));
            self.auto_job_over(j);
        }
    }

    /// The waits that go on now: the automation, the part, how long it still takes and how long it is, in milliseconds.
    pub(super) fn auto_waits(&self) -> Vec<(u32, u32, u64, u64)> {
        let now = sys::mono_ms();
        let of = |j: &Job| {
            let p = j.step.as_ref()?;
            match j.waits {
                Waits::Until(t) if p.kind == "wait" => Some((j.id, p.no, t.saturating_sub(now), p.ms())),
                Waits::Trigger(t) => Some((j.id, p.no, t.saturating_sub(now), await_ms(p))),
                _ => None,
            }
        };
        self.auto.jobs.iter().filter_map(of).collect()
    }

    /// Whether what started this one is over.
    fn auto_is_over(&mut self, j: &Job) -> bool {
        let is_over = |f: &mut Follow, all: &[Rule], now: &Now| all.iter().find(|r| r.id == j.id && r.on).is_some_and(|r| f.is_over((j.id, 0), r.joined(), j.by, now));
        !j.tried && self.with_now(false, is_over) == Some(true)
    }

    /// Whether it has started too often: two of them may start each other again and again.
    fn auto_spins(&mut self, id: u32) -> bool {
        let now = sys::mono_ms();
        let all = self.auto.starts.entry(id).or_default();
        all.retain(|t| now < t + 60_000);
        all.push(now);
        all.len() > MOST_STARTS
    }

    /// `tried`: somebody only wants to see what it does.
    pub(super) fn auto_triggered(&mut self, id: u32, by: u32, tried: bool) {
        let Some(r) = self.settings.rule(id).cloned() else { return };
        if let Some(no) = self.with_now(false, |f, _, now| f.stops(&r.ifs, by, now)).unwrap_or(Some(0)) {
            log::info!("automation {id}: triggered, but its conditions are not met");
            self.note_run(&r, by, Some(no));
            return self.refresh();
        }
        let runs = self.auto.jobs.iter().filter(|j| j.id == id && j.of == 0).count();
        match r.again {
            Again::Ignore | Again::Wait if runs > if r.again == Again::Wait { MOST_WAIT } else { 0 } => {
                self.note_run(&r, by, Some(0));
                return self.refresh();
            }
            Again::StartOver => {
                for no in self.auto.jobs.iter().filter(|j| j.id == id && j.of == 0).map(|j| j.run).collect::<Vec<_>>() {
                    self.run_note(no, "It started over", None);
                }
                self.auto_stop(id);
            }
            _ => {}
        }
        if !tried && self.auto_spins(id) {
            log::warn!("automation {id}: started too often, and is off now");
            self.auto.starts.remove(&id);
            let why = format!("It started more than {MOST_STARTS} times in a minute, so it was turned off.");
            let no = self.note_run(&r, by, None);
            self.run_note(no, why.trim_end_matches('.'), None);
            self.run_did(no, None, true, "");
            if let Some(i) = self.settings.rules.iter().position(|r| r.id == id) {
                self.turn_rule(i, false);
            }
            self.remember(r.title(), &why, "");
            return self.refresh();
        }
        log::info!("automation {id} begins");
        self.auto.results.remove(&id);
        self.auto.last.insert(id, chrono::Utc::now().timestamp());
        self.save_last();
        self.auto_job(id, r.title(), r.then.clone(), by);
        let run = self.note_run(&r, by, None);
        if let Some(j) = self.auto.jobs.last_mut() {
            (j.run, j.tried) = (run, tried);
        }
        self.refresh();
    }

    fn auto_job(&mut self, id: u32, title: &str, steps: Vec<Part>, by: u32) {
        self.auto.last_job += 1;
        let key = self.auto.last_job;
        let walk = Walk::new(steps);
        self.auto.jobs.push(Job {
            id,
            key,
            of: 0,
            turn: key,
            tried: true,
            by,
            title: title.into(),
            walk,
            step: None,
            waits: Waits::Nothing,
            yes: false,
            failed: vec![],
            run: 0,
            stops: false,
        });
    }

    /// These actions of it are done at the same time from now on.
    fn auto_part_ways(&mut self, j: &Job, all: Vec<Vec<Part>>) {
        for steps in all {
            self.auto_job(j.id, &j.title, steps, j.by);
            if let Some(new) = self.auto.jobs.last_mut() {
                (new.of, new.turn, new.run, new.tried) = (j.key, j.turn, j.run, j.tried);
            }
        }
    }

    /// Whether something that began before it has to be over first: a sound device changes over before its volume is
    /// set, and how things are is remembered before they change.
    fn auto_must_wait(&self, j: &Job, p: &Part) -> bool {
        let sound = matches!(p.kind.as_str(), "volume" | "mute");
        let first = |p: &Part| p.kind == "remember" || sound && matches!(p.kind.as_str(), "output" | "input");
        self.auto.jobs.iter().any(|o| o.turn == j.turn && o.of == j.of && o.key < j.key && o.step.as_ref().is_some_and(first))
    }

    /// Its actions go no further.
    pub(super) fn auto_stop(&mut self, id: u32) {
        let (gone, rest) = std::mem::take(&mut self.auto.jobs).into_iter().partition(|j| j.id == id);
        self.auto.jobs = rest;
        for j in gone {
            if j.of == 0 {
                self.run_did(j.run, None, true, "");
            }
            notes::close_key(&yes_key(j.key));
        }
    }

    /// It was turned off, changed or removed.
    pub(super) fn auto_leave(&mut self, id: u32) {
        for no in self.auto.jobs.iter().filter(|j| j.id == id && j.of == 0).map(|j| j.run).collect::<Vec<_>>() {
            self.run_note(no, "It was changed or turned off while it ran", None);
        }
        self.auto_stop(id);
        self.auto.follow.forget((id, 0));
    }

    /// There is nothing to put back any more.
    pub(super) fn auto_forget(&mut self, id: u32) {
        if self.auto.held.remove(&id).is_some() {
            self.save_held();
        }
    }

    pub(super) fn auto_at_work(&self, id: u32) -> bool {
        self.auto.jobs.iter().any(|j| j.id == id)
    }

    fn save_held(&self) {
        if sys::is_demo() {
            return;
        }
        let all: BTreeMap<&u32, &Held> = self.auto.held.iter().filter(|(id, _)| **id != TRY).collect();
        let done = match all.is_empty() {
            true => std::fs::remove_file(file()).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) }),
            false => std::fs::write(file(), serde_json::to_string(&all).unwrap_or_default()),
        };
        if let Err(e) = done {
            log::warn!("what automations remember cannot be kept: {e}");
        }
    }

    /// (without those that are gone)
    fn save_last(&mut self) {
        let there: Vec<u32> = self.settings.rules.iter().map(|r| r.id).collect();
        let all: HashMap<u32, i64> = self.auto.last.iter().filter(|(id, _)| there.contains(id)).map(|(a, b)| (*a, *b)).collect();
        if !sys::is_demo() {
            if let Err(e) = std::fs::write(last_file(), serde_json::to_string(&all).unwrap_or_default()) {
                log::warn!("when automations were triggered cannot be kept: {e}");
            }
        }
    }

    pub(super) fn save_runs(&self) {
        if !sys::is_demo() {
            if let Err(e) = std::fs::write(runs_file(), serde_json::to_string(&self.auto.runs).unwrap_or_default()) {
                log::warn!("what automations did cannot be kept: {e}");
            }
        }
    }

    /// Those that still remember something from before the app ended.
    fn resume_autos(&mut self) {
        if sys::is_demo() {
            return;
        }
        self.auto.last = std::fs::read_to_string(last_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        // (in front of them may be what has just run)
        let mut runs: Vec<Run> = std::fs::read_to_string(runs_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        windowsill::core::patch::cut_short(&mut runs);
        self.auto.runs.extend(runs.into_iter().filter(|r| self.settings.rule(r.rule).is_some()));
        let n = self.auto.runs.len() as u64;
        self.auto.runs.iter_mut().zip((1..=n).rev()).for_each(|(r, no)| r.no = no);
        self.save_runs();
        self.auto.held = std::fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        self.auto.held.retain(|id, _| self.settings.rules.iter().any(|r| r.id == *id));
        self.save_held();
        for (id, h) in self.auto.held.clone() {
            let Some(r) = self.settings.rule(id).filter(|r| r.on).cloned() else { continue };
            self.auto.follow.resume((id, 0), &r.when);
            if !h.windows.is_empty() {
                self.auto_job(id, r.title(), h.windows, 0);
            }
        }
    }

    // ---------------------------------------------------------------- trying it out

    /// Does what it would do if this trigger had gone off. `kept`: how the picture was before the sliders in the
    /// editor moved.
    pub(super) fn auto_try(&mut self, r: &Rule, by: u32, kept: Vec<Kept>) {
        self.auto_stop(TRY);
        self.auto.results.remove(&TRY);
        self.auto_job(TRY, r.title(), r.then.clone(), by);
        if let Some(j) = self.auto.jobs.last_mut() {
            j.walk.insert(steps_back(kept, 0));
        }
    }

    /// How the picture was before the sliders moved.
    pub(super) fn auto_put_back(&mut self, kept: Vec<Kept>) {
        self.auto_job(u32::MAX, "", steps_back(kept, 0), 0);
    }

    pub(super) fn auto_try_stop(&mut self) {
        self.auto_stop(TRY);
        self.refresh();
    }

    /// The number of the action that is being tried out. None: nothing is.
    pub(super) fn auto_tries(&self) -> Option<u32> {
        let mut all = self.auto.jobs.iter().filter(|j| j.id == TRY).peekable();
        all.peek()?;
        Some(all.find_map(|j| j.step.as_ref()).map_or(0, |p| p.no))
    }

    // ---------------------------------------------------------------- at work

    fn auto_work(&mut self, now: u64) {
        let mut seen = vec![];
        let mut i = 0;
        let mut changed = false;
        while i < self.auto.jobs.len() {
            let (id, turn) = (self.auto.jobs[i].id, self.auto.jobs[i].turn);
            // (one after the other: the next one waits for its turn)
            if seen.iter().any(|s: &(u32, u64)| s.0 == id && s.1 != turn) {
                i += 1;
                continue;
            }
            seen.push((id, turn));
            let mut j = self.auto.jobs.remove(i);
            let was = (j.step.as_ref().map(|p| p.no), j.waits.clone());
            let over = self.auto_go_on(&mut j, now);
            changed |= over || was != (j.step.as_ref().map(|p| p.no), j.waits.clone());
            if j.stops {
                let (others, rest) = std::mem::take(&mut self.auto.jobs).into_iter().partition(|o| o.turn == turn);
                (self.auto.jobs, i) = (rest, 0);
                for o in others {
                    notes::close_key(&yes_key(o.key));
                    j.failed.extend(o.failed);
                }
                j.of = 0;
                self.auto_job_over(j);
            } else if over {
                self.auto_job_over(j);
            } else {
                self.auto.jobs.insert(i.min(self.auto.jobs.len()), j);
                i += 1;
            }
        }
        if changed {
            self.refresh();
        }
    }

    fn auto_job_over(&mut self, j: Job) {
        let mut failed = j.failed;
        if let Some(all) = self.auto.jobs.iter_mut().find(|o| o.key == j.of) {
            return all.failed.extend(failed);
        }
        failed.dedup();
        self.run_did(j.run, None, true, &failed.join(". "));
        if failed.is_empty() {
            return;
        }
        let text = format!("{}.", failed.join(". "));
        log::warn!("automation {}: {} actions did not work", j.id, failed.len());
        if j.id != TRY {
            // (under the bell only: this may be in the middle of a game)
            self.remember(&j.title, &text, "");
        }
        self.auto.results.insert(j.id, text);
    }

    /// Does actions up to one that takes a while. True: that was the last one.
    fn auto_go_on(&mut self, j: &mut Job, now: u64) -> bool {
        loop {
            let wait = j.step.as_ref().filter(|p| p.kind == "wait" && p.ends && matches!(j.waits, Waits::Until(t) if now < t)).map(|p| p.no);
            if let Some(no) = wait.filter(|_| self.auto_is_over(j)) {
                let by = self.settings.rule(j.id).and_then(|r| r.part(j.by)).map(|p| p.title(Section::When, &self.world())).unwrap_or_default();
                self.run_note(j.run, &format!("A wait stopped, because this was over: {by}"), Some(no));
                return true;
            }
            let over = match &j.waits {
                // (Home Assistant is looked at again below)
                Waits::Nothing | Waits::Home(_) => false,
                Waits::Until(t) | Waits::Answer(_, t) | Waits::Here(_, t) | Waits::Yes(t) | Waits::Trigger(t) if now < *t => return false,
                Waits::Same if self.auto.jobs.iter().any(|o| o.of == j.key) => return false,
                Waits::Button(id) if self.runs_now.iter().any(|r| r.button.id == *id) => return false,
                Waits::Yes(_) => {
                    notes::close_key(&yes_key(j.key));
                    true
                }
                _ => true,
            };
            if over {
                self.run_past(j.run, j.step.iter().map(|p| p.no));
                (j.waits, j.step, j.yes) = (Waits::Nothing, None, false);
            }
            if j.step.is_none() {
                let by = j.by;
                let next = j.walk.next(&mut |ifs| self.auto_met(ifs, by));
                self.run_past(j.run, j.walk.past.drain(..));
                match next {
                    Next::Do(p) => j.step = Some(p),
                    Next::Same(all) => {
                        self.auto_part_ways(j, all);
                        j.waits = Waits::Same;
                        return false;
                    }
                    Next::Over(p) => {
                        let no = self.with_now(false, |f, _, now| f.stops(&p.ifs, by, now)).flatten().unwrap_or(p.no);
                        let what = p.ifs.iter().find(|p| p.no == no).map(|p| p.title(Section::Ifs, &self.world())).unwrap_or_default();
                        self.run_note(j.run, &format!("Not true at the time: {what}"), Some(no));
                        return true;
                    }
                    Next::Stop => {
                        j.stops = true;
                        return true;
                    }
                    Next::Round => return false,
                    Next::End => return true,
                }
            }
            let Some(mut p) = j.step.clone() else { return true };
            if self.auto_must_wait(j, &p) {
                return false;
            }
            let did = self.auto_step(j, &mut p, now);
            j.waits = Waits::Nothing;
            if !matches!(did, Did::Failed(_) | Did::Wait(Waits::Yes(_) | Waits::Home(_))) {
                self.run_did(j.run, Some(p.no), false, "");
                if j.id == TRY && self.auto.editor.is_shut() {
                    self.try_did();
                }
            }
            match did {
                Did::Wait(w) => {
                    j.waits = w;
                    return false;
                }
                Did::Done => {}
                Did::Failed(why) => {
                    log::warn!("automation {}: an action did not work: {why}", j.id);
                    j.failed.push(why);
                }
            }
            (j.step, j.yes) = (None, false);
        }
    }

    /// How long to wait for Home Assistant. None: long enough.
    fn auto_waits_home(&self, j: &Job, now: u64) -> Option<Did> {
        let until = match j.waits {
            Waits::Home(t) => t,
            _ => now + if now < self.started + EARLY_MS { EARLY_MS } else { LATE_MS },
        };
        (now < until && self.settings.paired()).then_some(Did::Wait(Waits::Home(until)))
    }

    /// Remembers how these things are now.
    fn auto_remember(&mut self, j: &Job, p: &Part, now: u64) -> Did {
        let id = |key: &str| key.strip_prefix("device:").map(str::to_string);
        let ready = self.is_online() && !self.home.rooms.is_empty();
        if !ready && p.what.iter().any(|t| id(&t.key).is_some()) {
            if let Some(wait) = self.auto_waits_home(j, now) {
                return wait;
            }
        }
        let mut unknown = vec![];
        for t in &p.what {
            let device = id(&t.key).filter(|_| ready).and_then(|id| self.home.device(&id));
            let new = keep::read(&t.key, self.facts.as_deref(), device.as_ref());
            // (what it was the last time is of no use any more)
            let h = self.auto.held.entry(j.id).or_default();
            h.kept.retain(|k| k.key != t.key);
            h.windows.retain(|w| format!("windows:{}", w.id) != t.key);
            match new {
                Some(mut k) => {
                    k.back.iter_mut().filter(|b| b.name.is_empty()).for_each(|b| b.name = t.name.clone());
                    h.kept.push(k);
                }
                None => unknown.push(t.name.clone()),
            }
        }
        self.save_held();
        match unknown.is_empty() {
            true => Did::Done,
            false => Did::Failed(format!("{}: not known, so it cannot be put back", unknown.join(", "))),
        }
    }

    fn auto_step(&mut self, j: &mut Job, p: &mut Part, now: u64) -> Did {
        let device = (p.kind == "device" || p.kind == "camera").then(|| self.home.device(&p.id)).flatten();
        if matches!(p.kind.as_str(), "device" | "camera") {
            let ready = self.is_online() && !self.home.rooms.is_empty();
            if !ready || device.as_ref().is_some_and(|d| !d.available) {
                if let Some(wait) = self.auto_waits_home(j, now) {
                    return wait;
                }
                let name = device.as_ref().map_or(p.name.clone(), |d| self.name_of(&p.id, d));
                return Did::Failed(if ready { format!("{name}: not available") } else { "Home Assistant is not reached".into() });
            }
            let Some(d) = &device else { return Did::Failed(format!("{}: no longer shared with this PC", p.name)) };
            if p.is == TOGGLE {
                p.is = if d.on == Some(true) { "off" } else { "on" }.into();
            }
        }
        if let Some((question, word)) = self.auto_question(p, device.as_ref()).filter(|_| !j.yes) {
            let mut c = Card::new(&yes_key(j.key), "lock-open-variant-outline", notes::ORANGE, &question, &format!("\"{}\" wants to do this.", j.title));
            c.buttons = vec![(word.into(), Then::Auto(j.key, true)), ("No".into(), Then::Auto(j.key, false))];
            (c.seconds, c.closes, c.sound) = (None, false, notes::Sound::Reminder);
            notes::show(c);
            return Did::Wait(Waits::Yes(now + YES_MS));
        }
        match p.kind.as_str() {
            "remember" => return self.auto_remember(j, p, now),
            "back" => {
                let held = self.auto.held.remove(&j.id).unwrap_or_default();
                self.save_held();
                j.walk.insert(steps_back(held.kept, p.no));
                return Did::Done;
            }
            _ => {}
        }
        self.auto_do(j, p, now)
    }

    /// What has to be asked first.
    fn auto_question(&self, p: &Part, d: Option<&Device>) -> Option<(String, &'static str)> {
        match p.kind.as_str() {
            "device" => {
                let d = d?;
                windowsill::core::risk::question(d, &self.name_of(&p.id, d), &p.step().action()?)
            }
            "button" => {
                let (_, what) = self.button_risk(&p.id)?;
                Some((format!("Press \"{}\"? {what}", p.name), "Yes"))
            }
            _ => None,
        }
    }

    fn auto_do(&mut self, j: &Job, p: &Part, now: u64) -> Did {
        let monitor = Some(p.id.clone()).filter(|m| !m.is_empty());
        let number = p.number.unwrap_or(0.0);
        log::debug!("automation {}: {} {} {} {:?} {:?}", j.id, p.kind, p.id, p.is, p.number, p.levels);
        match p.kind.as_str() {
            "nvidia" | "windows" => {
                let way = if p.kind == "nvidia" { Way::Nvidia } else { Way::Windows };
                let (wish, levels) = match p.preset {
                    None => {
                        let l = p.levels.unwrap_or_default();
                        (Wish::Picture(monitor, way, l.values(way)), l)
                    }
                    Some(id) => {
                        let found = if id == 0 {
                            Some((STANDARD.to_string(), Levels::default()))
                        } else {
                            self.settings.presets.iter().find(|p| p.id == id && p.way == way).map(|p| (p.name.clone(), p.levels))
                        };
                        let Some((name, levels)) = found else { return Did::Failed("The picture preset was deleted".into()) };
                        (Wish::Preset(monitor, way, name, Some(levels)), levels)
                    }
                };
                // (it has to be set again if the app starts anew before that is put back)
                let all = |k: &Kept| p.id.is_empty() && k.key.starts_with("windows:") || k.key == format!("windows:{}", p.id);
                if let Some(h) = self.auto.held.get_mut(&j.id).filter(|h| way == Way::Windows && h.kept.iter().any(all)) {
                    h.windows.retain(|w| !p.id.is_empty() && w.id != p.id);
                    h.windows.push(p.clone());
                    self.save_held();
                }
                self.pictured_at = now;
                for s in self.facts.iter_mut().flat_map(|f| &mut f.screens).filter(|s| p.id.is_empty() || s.id == p.id) {
                    let l = if way == Way::Nvidia { &mut s.nvidia } else { &mut s.windows };
                    if l.is_some() {
                        (*l, s.changed) = (Some(levels), true);
                    }
                }
                self.auto_wish(wish)
            }
            "normal" => self.auto_wish(Wish::PictureNormal(monitor, Way::read(&p.is))),
            "output" | "input" => {
                let (output, calls) = (p.kind == "output", p.is == "calls");
                if let Some(s) = self.facts.as_mut().and_then(|f| f.sound.as_mut()) {
                    let to = match (output, calls) {
                        (true, false) => &mut s.output,
                        (true, true) => &mut s.output_calls,
                        (false, false) => &mut s.input,
                        (false, true) => &mut s.input_calls,
                    };
                    *to = Some(p.id.clone());
                }
                let which = match (output, calls) {
                    (true, false) => SoundUse::Output,
                    (true, true) => SoundUse::OutputCalls,
                    (false, false) => SoundUse::Input,
                    (false, true) => SoundUse::InputCalls,
                };
                self.auto_wish(Wish::Sound(which, p.id.clone()))
            }
            "volume" => {
                let is = self.facts.as_ref().and_then(|f| f.volume);
                let v = match (p.is.as_str(), is) {
                    ("up", Some(v)) => v as f64 + number,
                    ("down", Some(v)) => v as f64 - number,
                    ("up" | "down", None) => return Did::Failed("This PC has no sound device in use".into()),
                    _ => number,
                };
                self.auto_act(PcAction::Volume(v.clamp(0.0, 100.0).round() as u8))
            }
            "mute" => {
                let is = self.facts.as_ref().and_then(|f| f.muted) == Some(true);
                // ("off": the sound)
                self.auto_act(PcAction::Muted(match p.is.as_str() {
                    "on" => false,
                    "over" => !is,
                    _ => true,
                }))
            }
            "media" => self.auto_wish(Wish::Media(match p.is.as_str() {
                "next" => MediaKey::Next,
                "previous" => MediaKey::Previous,
                _ => MediaKey::PlayPause,
            })),
            "monitors" => self.auto_act(PcAction::Monitors(p.is == "on")),
            "lock" => self.auto_act(PcAction::Lock),
            "power" => {
                let Some(a) = PcAction::read(&p.is, &serde_json::Value::Null).filter(|a| a.counts_down()) else {
                    return Did::Failed("This version does not know an action".into());
                };
                let warn = number.clamp(1.0, 60.0) as u64;
                self.announce_power(Plan::new(a, &serde_json::json!({ "warn": warn }), now, 0));
                Did::Done
            }
            "device" => {
                let name = self.home.device(&p.id).map_or(p.name.clone(), |d| self.name_of(&p.id, &d));
                match p.step().action() {
                    None => Did::Failed(format!("{name}: this version does not know the command")),
                    Some(a) => match self.ask_home(&p.id, a) {
                        Some(seq) => Did::Wait(Waits::Answer(seq, now + ANSWER_MS)),
                        None => Did::Failed("Home Assistant is not reached".into()),
                    },
                }
            }
            "button" if self.settings.button(&p.id).is_none() => Did::Failed(format!("The button \"{}\" was deleted", p.name)),
            "button" => {
                self.press_button(&p.id, false);
                Did::Wait(Waits::Button(p.id.clone()))
            }
            "camera" => {
                self.open_camera(&p.id);
                Did::Done
            }
            "note" => {
                self.report(&j.title, p.text.trim(), "");
                Did::Done
            }
            "say" => {
                self.announce(p.text.trim().to_string(), false);
                Did::Done
            }
            "wait" => Did::Wait(Waits::Until(now + p.ms())),
            "await" => Did::Wait(Waits::Trigger(now + await_ms(p))),
            _ => Did::Failed("This version does not know an action".into()),
        }
    }

    /// Numbers below zero: nobody at Home Assistant waits for the answer.
    fn auto_token(&mut self) -> i64 {
        self.auto.token -= 1;
        self.auto.token
    }

    fn auto_wish(&mut self, w: Wish) -> Did {
        let token = self.auto_token();
        pc::wish(w, Some(token));
        Did::Wait(Waits::Here(token, sys::mono_ms() + ANSWER_MS))
    }

    fn auto_act(&mut self, a: PcAction) -> Did {
        if let Some(f) = &mut self.facts {
            match a {
                PcAction::Volume(v) => f.volume = Some(v),
                PcAction::Muted(on) => f.muted = Some(on),
                _ => {}
            }
        }
        let token = self.auto_token();
        pc::act(a, false, tray::window(), Some(token));
        Did::Wait(Waits::Here(token, sys::mono_ms() + ANSWER_MS))
    }

    /// This PC has done a step, or not.
    pub(super) fn auto_done(&mut self, token: i64, error: Option<String>) {
        let now = sys::mono_ms();
        let Some(j) = self.auto.jobs.iter_mut().find(|j| matches!(j.waits, Waits::Here(t, _) if t == token)) else { return };
        let settles = j.step.as_ref().is_some_and(|p| matches!(p.kind.as_str(), "output" | "input"));
        // (the next tick goes on)
        j.waits = Waits::Until(if settles && error.is_none() { now + SOUND_MS } else { now });
        j.failed.extend(error);
    }

    /// True if the answer was for a step of an automation.
    pub(super) fn auto_answered(&mut self, seq: u64, ok: bool, message: &str) -> bool {
        let Some(i) = self.auto.jobs.iter().position(|j| matches!(j.waits, Waits::Answer(s, _) if s == seq)) else { return false };
        let (id, name) = self.auto.jobs[i].step.as_ref().map(|p| (p.id.clone(), p.name.clone())).unwrap_or_default();
        let name = self.home.device(&id).map_or(name, |d| self.name_of(&id, &d));
        let j = &mut self.auto.jobs[i];
        if !ok {
            j.failed.push(format!("{name}: {}", if message.is_empty() { "Home Assistant could not do that" } else { message.trim_end_matches('.') }));
        }
        j.waits = Waits::Until(0);
        true
    }

    /// "Unlock the front door?" was answered.
    pub(super) fn auto_allowed(&mut self, key: u64, yes: bool) {
        if let Some(j) = self.auto.jobs.iter_mut().find(|j| j.key == key && matches!(j.waits, Waits::Yes(_))) {
            (j.yes, j.waits) = (yes, if yes { Waits::Nothing } else { Waits::Until(0) });
        }
    }

    // ---------------------------------------------------------------- test hooks

    /// "slept" (for a minute), "locked", "unlocked", "idle:12", "full", "clear", "runs:Game", "front:Game", "closed:Game".
    pub(super) fn pretend(&mut self, what: &str) {
        if what == "slept" {
            return self.auto_slept(sys::mono_ms(), sys::mono_ms() + 60_000);
        }
        let p = self.auto.pretend.get_or_insert_with(Pretend::default);
        let (what, name) = what.split_once(':').unwrap_or((what, ""));
        match what {
            "locked" => p.locked = true,
            "unlocked" => p.locked = false,
            "idle" => p.idle = name.parse().unwrap_or(0),
            "full" => p.full = true,
            "runs" | "front" => {
                if !p.programs.iter().any(|o| o == name) {
                    p.programs.push(name.into());
                }
                if what == "front" {
                    p.front = Some(name.into());
                }
            }
            "closed" => {
                p.programs.retain(|o| o != name);
                p.front = p.front.take().filter(|f| f != name);
            }
            _ => p.full = false,
        }
    }

    /// An automation as it is in settings.json.
    pub fn pretend_auto(&mut self, text: &str) {
        match serde_json::from_str::<Rule>(text) {
            Ok(r) => drop(self.settings.add_rule(r)),
            Err(e) => log::warn!("no automation: {e}"),
        }
        self.refresh();
    }
}

impl Autos {
    /// Whether the user signed in to Windows just now. True once.
    fn just_signed_in(&mut self, now: u64, started: u64) -> bool {
        !std::mem::replace(&mut self.signed, true) && now < started + 60_000 && pc::just_signed_in()
    }
}

fn yes_key(job: u64) -> String {
    format!("auto:{job}")
}

/// The actions that put it back, the last thing first. They count as the one with this number.
fn steps_back(kept: Vec<Kept>, no: u32) -> Vec<Part> {
    kept.into_iter().rev().flat_map(|k| k.back).map(|p| Part { no, ..p }).collect()
}
