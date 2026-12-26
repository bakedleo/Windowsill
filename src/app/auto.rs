//! Automations at work (core/auto.rs, core/follow.rs, core/undo.rs): when one begins it does its steps, and when
//! it is over it puts everything back. Their page in Settings is in autoedit.rs.

use crate::app::autoedit::Editor;
use crate::app::notes::{self, Card, Then};
use crate::app::state::App;
use crate::app::ui::PAGE_AUTO;
use crate::app::{pc, sys, tray};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use windowsill::core::auto::{complete, End, Part, Rule, World, TOGGLE};
use windowsill::core::button::is_button;
use windowsill::core::follow::{Follow, News, Now};
use windowsill::core::pc::{is_own, MediaKey, PcAction, Plan, SoundUse, Wish};
use windowsill::core::picture::{Levels, Way, STANDARD};
use windowsill::core::protocol::Device;
use windowsill::core::undo::{self, Kept, CANCEL};

/// A device that says nothing for this long is not waited for.
const ANSWER_MS: u64 = 8000;
/// So long a step waits for Home Assistant: right after the start, and later on.
const EARLY_MS: u64 = 120_000;
const LATE_MS: u64 = 10_000;
/// Windows changes over to another sound device, before its volume is looked at.
const SOUND_MS: u64 = 1200;
/// So long "Unlock the front door?" waits for a click.
const YES_MS: u64 = 5 * 60_000;
/// "Try it" puts things back after so long.
const TRY_MS: u64 = 3000;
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
}

/// Steps being done.
#[derive(Debug, Clone)]
struct Job {
    id: u32,
    title: String,
    steps: Vec<Part>,
    at: usize,
    waits: Waits,
    /// The user has said yes to the step it is at.
    yes: bool,
    /// Remembers how things were.
    keeps: bool,
    /// The steps that put things back.
    back: bool,
    failed: Vec<String>,
}

/// One that will be over some time.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Active {
    rule: Rule,
    kept: Vec<Kept>,
    /// It is over, and this is still to be put back.
    over: Option<Vec<Part>>,
}

#[derive(Default)]
pub struct Autos {
    follow: Follow,
    active: Vec<Active>,
    jobs: Vec<Job>,
    /// What went wrong the last time.
    pub results: HashMap<u32, String>,
    /// When each was triggered the last time, in seconds of UTC.
    pub last: HashMap<u32, i64>,
    token: i64,
    started: bool,
    /// It was looked at whether the user has just signed in.
    signed: bool,
    /// Those that were at work when the app ended: the picture through Windows went with it.
    renew: Vec<u32>,
    /// The one that is tried out is over then.
    try_until: Option<u64>,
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

/// "All sound" is two things to Windows, and both can be put back.
fn expand(steps: &[Part]) -> Vec<Part> {
    let two = |p: &Part| ["not_calls", "calls"].map(|is| Part { is: is.into(), ..p.clone() }).to_vec();
    steps.iter().flat_map(|p| if matches!(p.kind.as_str(), "output" | "input") && p.is == "all" { two(p) } else { vec![p.clone()] }).collect()
}

enum Did {
    Done,
    Wait(Waits),
    Failed(String),
    /// The rest is left out.
    End,
}

impl App {
    pub(super) fn needs_programs(&self) -> bool {
        self.settings.rules.iter().any(|r| r.on && r.needs_programs()) || self.settings_open() && self.settings_win.as_ref().is_some_and(|w| w.get_page() == PAGE_AUTO)
    }

    pub(super) fn has_autos(&self) -> bool {
        self.settings.rules.iter().any(|r| r.on) || !self.auto.active.is_empty() || !self.auto.jobs.is_empty()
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
        }
    }

    // ---------------------------------------------------------------- what begins and ends

    pub(super) fn auto_tick(&mut self, now: u64) {
        self.end_preview();
        if !std::mem::replace(&mut self.auto.started, true) {
            self.resume_autos();
        }
        if self.auto.try_until.is_some_and(|t| now >= t) {
            self.auto_over(TRY);
        }
        if self.has_autos() {
            self.name_devices();
            let signed_in = self.facts.is_some() && self.auto.just_signed_in(now, self.started);
            let news = self.follow_autos(signed_in);
            for n in news {
                match n {
                    News::Begins { id, lasts } => {
                        if let Some(r) = self.settings.rule(id).cloned() {
                            self.auto_begins(r, lasts);
                        }
                    }
                    News::Over { id } => self.auto_over(id),
                }
            }
        }
        self.auto_work(now);
    }

    fn with_now<T>(&mut self, signed_in: bool, what: impl FnOnce(&mut Follow, &[Rule], &Now) -> T) -> Option<T> {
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

    fn follow_autos(&mut self, signed_in: bool) -> Vec<News> {
        let news = self.with_now(signed_in, |f, rules, now| f.look(rules, now)).unwrap_or_default();
        for id in std::mem::take(&mut self.auto.renew) {
            let Some(r) = self.auto.active.iter().find(|a| a.rule.id == id && a.over.is_none()).map(|a| a.rule.clone()) else { continue };
            if news.contains(&News::Over { id }) {
                continue;
            }
            if self.with_now(false, |f, _, now| f.is_so(&r, now)) == Some(true) {
                let steps = r.then.iter().filter(|p| p.kind == "windows").cloned().collect();
                self.auto_job(&r, steps, false, false);
            } else {
                self.auto.renew.push(id);
            }
        }
        news
    }

    fn auto_begins(&mut self, r: Rule, lasts: bool) {
        log::info!("automation {} begins", r.id);
        self.auto_stop(r.id);
        if lasts {
            self.auto.active.retain(|a| a.rule.id != r.id || a.over.is_some());
            self.auto.active.push(Active { rule: r.clone(), ..Default::default() });
            self.save_active();
        }
        self.auto.results.remove(&r.id);
        self.auto.last.insert(r.id, chrono::Utc::now().timestamp());
        self.save_last();
        let keeps = lasts && r.end == End::Back;
        self.auto_job(&r, r.then.clone(), keeps, false);
        self.refresh();
    }

    fn auto_job(&mut self, r: &Rule, steps: Vec<Part>, keeps: bool, back: bool) {
        let steps = expand(&steps);
        self.auto.jobs.push(Job { id: r.id, title: r.title().into(), steps, at: 0, waits: Waits::Nothing, yes: false, keeps, back, failed: vec![] });
    }

    /// Its steps go no further. What puts things back does.
    fn auto_stop(&mut self, id: u32) {
        self.auto.jobs.retain(|j| j.id != id || j.back);
        notes::close_key(&yes_key(id));
    }

    pub(super) fn auto_over(&mut self, id: u32) {
        if id == TRY {
            self.auto.try_until = None;
        }
        let Some(i) = self.auto.active.iter().position(|a| a.rule.id == id && a.over.is_none()) else { return };
        log::info!("automation {id} is over");
        let r = self.auto.active[i].rule.clone();
        if r.end != End::Leave {
            self.auto_stop(id);
        }
        let mut a = self.auto.active.remove(i);
        match r.end {
            End::Back => {
                let mut later: Vec<&mut Vec<Kept>> = self.auto.active[i..].iter_mut().filter(|a| a.over.is_none()).map(|a| &mut a.kept).collect();
                let steps = undo::over(std::mem::take(&mut a.kept), &mut later);
                if !steps.is_empty() {
                    a.over = Some(steps.clone());
                    self.auto.active.insert(i, a);
                    self.auto_job(&r, steps, false, true);
                }
            }
            End::Then => self.auto_job(&r, r.after.clone(), false, false),
            End::Leave => {}
        }
        self.save_active();
        self.refresh();
    }

    /// It was turned off, changed or removed: whatever it did is put back.
    pub(super) fn auto_leave(&mut self, id: u32) {
        self.auto_stop(id);
        if let Some(a) = self.auto.active.iter_mut().find(|a| a.rule.id == id && a.over.is_none()) {
            // (its other steps for the end were meant for something else)
            if a.rule.end == End::Then {
                a.rule.end = End::Leave;
            }
            self.auto_over(id);
        }
        self.auto.follow.forget(id);
    }

    /// It was changed or turned on. One that was at work goes on with its new steps, if it still would be.
    /// `kept`: how things were before all that.
    pub(super) fn auto_again(&mut self, r: &Rule, was_at_work: bool, kept: Vec<Kept>) {
        let so = self.with_now(false, |f, _, now| if was_at_work { f.is_so(r, now) } else { f.at_once(r, now) }) == Some(true);
        if r.on && so {
            self.auto.follow.start(r);
            self.auto_begins(r.clone(), true);
            if let Some(a) = self.auto.active.iter_mut().find(|a| a.rule.id == r.id && a.over.is_none()).filter(|_| r.end == End::Back) {
                a.kept = kept;
                self.save_active();
            }
        }
    }

    pub(super) fn auto_at_work(&self, id: u32) -> bool {
        self.auto.active.iter().any(|a| a.rule.id == id && a.over.is_none()) || self.auto.jobs.iter().any(|j| j.id == id)
    }

    fn save_active(&self) {
        if sys::is_demo() {
            return;
        }
        let all: Vec<&Active> = self.auto.active.iter().filter(|a| a.rule.id != TRY || a.over.is_some()).collect();
        let done = match all.is_empty() {
            true => std::fs::remove_file(file()).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) }),
            false => std::fs::write(file(), serde_json::to_string(&all).unwrap_or_default()),
        };
        if let Err(e) = done {
            log::warn!("what automations have changed cannot be kept: {e}");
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

    /// Those that were at work when the app ended.
    fn resume_autos(&mut self) {
        if sys::is_demo() {
            return;
        }
        self.auto.last = std::fs::read_to_string(last_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let all: Vec<Active> = std::fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        for a in all {
            let r = a.rule.clone();
            let back = a.over.clone();
            let there = self.settings.rule(r.id).is_some_and(|now| now.on && now.when == r.when);
            self.auto.active.push(a);
            if let Some(steps) = back {
                self.auto_job(&r, steps, false, true);
            } else if there {
                self.auto.follow.resume(&r);
                self.auto.renew.push(r.id);
            } else {
                self.auto_over(r.id);
            }
        }
    }

    /// The ready-made ones of older versions did not know what their devices are called.
    fn name_devices(&mut self) {
        if !self.is_online() || self.home.rooms.is_empty() {
            return;
        }
        let mut rules = std::mem::take(&mut self.settings.rules);
        let mut changed = false;
        for p in rules.iter_mut().flat_map(|r| &mut r.then).filter(|p| p.kind == "device" && p.name.is_empty()) {
            if let Some(d) = self.home.device(&p.id) {
                changed |= complete(p, &self.name_with_room(&p.id, &d), &d);
            }
        }
        self.settings.rules = rules;
        if changed {
            self.save();
        }
    }

    // ---------------------------------------------------------------- trying it out

    /// `kept`: how the picture was before the sliders in the editor moved.
    pub(super) fn auto_try(&mut self, r: &Rule, kept: Vec<Kept>) {
        self.auto_leave(TRY);
        let mut r = Rule { id: TRY, ..r.clone() };
        if !r.ends() {
            r.end = End::Leave;
        }
        let back = r.end == End::Back;
        self.auto_begins(r, true);
        match self.auto.active.iter_mut().find(|a| a.rule.id == TRY && a.over.is_none()) {
            Some(a) if back => a.kept = kept,
            _ => self.auto.editor.preview = kept,
        }
    }

    /// How the picture was before the sliders moved. `r` waits for it, if there is one.
    pub(super) fn auto_put_back(&mut self, r: Option<&Rule>, kept: Vec<Kept>) {
        self.auto_job(r.unwrap_or(&Rule { id: u32::MAX, ..Default::default() }), undo::over(kept, &mut []), false, true);
    }

    /// What one has changed so far.
    pub(super) fn auto_keeps(&self, id: u32) -> Vec<Kept> {
        self.auto.active.iter().filter(|a| a.rule.id == id && a.over.is_none()).flat_map(|a| a.kept.clone()).collect()
    }

    pub(super) fn auto_try_stop(&mut self) {
        self.auto_leave(TRY);
        self.refresh();
    }

    /// The step that is being done: its place, and whether it is one of those for the end.
    pub(super) fn auto_tries(&self) -> Option<(Option<usize>, bool)> {
        let job = self.auto.jobs.iter().find(|j| j.id == TRY);
        let active = self.auto.active.iter().find(|a| a.rule.id == TRY)?;
        // (one for "all sound" is two)
        let at = job.filter(|j| !j.back).map(|j| expand_place(&active.rule.then, j.at));
        Some((at, active.over.is_some()))
    }

    // ---------------------------------------------------------------- at work

    fn auto_work(&mut self, now: u64) {
        let mut seen = vec![];
        let mut i = 0;
        let mut changed = false;
        while i < self.auto.jobs.len() {
            let id = self.auto.jobs[i].id;
            // (one after the other: first everything is put back, then it begins anew)
            if seen.contains(&id) {
                i += 1;
                continue;
            }
            seen.push(id);
            let mut j = self.auto.jobs[i].clone();
            let was = (j.at, j.waits.clone());
            let over = self.auto_go_on(&mut j, now);
            changed |= over || was != (j.at, j.waits.clone());
            // (something it did may have changed the list)
            let Some(at) = self.auto.jobs.iter().position(|o| o.id == id && o.back == j.back) else { continue };
            i = at + 1;
            if over {
                self.auto.jobs.remove(at);
                i = at;
                self.auto_job_over(j, now);
            } else {
                self.auto.jobs[at] = j;
            }
        }
        if changed {
            self.refresh();
        }
    }

    fn auto_job_over(&mut self, j: Job, now: u64) {
        if j.back {
            self.auto.active.retain(|a| a.rule.id != j.id || a.over.is_none());
            self.save_active();
        } else if j.id == TRY && self.auto.active.iter().any(|a| a.rule.id == TRY) {
            self.auto.try_until = Some(now + TRY_MS);
        }
        let mut failed = j.failed;
        failed.dedup();
        if failed.is_empty() {
            return;
        }
        let text = format!("{}.", failed.join(". "));
        log::warn!("automation {}: {} steps did not work", j.id, failed.len());
        if j.id != TRY {
            // (under the bell only: this may be in the middle of a game)
            self.remember(&j.title, &text, "");
        }
        self.auto.results.insert(j.id, text);
    }

    /// Does steps up to one that takes a while. True: that was the last one.
    fn auto_go_on(&mut self, j: &mut Job, now: u64) -> bool {
        loop {
            let Some(mut p) = j.steps.get(j.at).cloned() else { return true };
            match &j.waits {
                Waits::Nothing => {}
                Waits::Until(t) if now < *t => return false,
                Waits::Until(_) => {
                    (j.waits, j.at, j.yes) = (Waits::Nothing, j.at + 1, false);
                    continue;
                }
                Waits::Answer(_, t) | Waits::Here(_, t) if now < *t => return false,
                Waits::Answer(..) | Waits::Here(..) => {
                    (j.waits, j.at, j.yes) = (Waits::Nothing, j.at + 1, false);
                    continue;
                }
                Waits::Button(id) => {
                    if self.runs_now.iter().any(|r| r.button.id == *id) {
                        return false;
                    }
                    (j.waits, j.at, j.yes) = (Waits::Nothing, j.at + 1, false);
                    continue;
                }
                Waits::Yes(t) if now < *t => return false,
                Waits::Yes(_) => {
                    notes::close_key(&yes_key(j.id));
                    (j.waits, j.at, j.yes) = (Waits::Nothing, j.at + 1, false);
                    continue;
                }
                // (looked at again below)
                Waits::Home(_) => {}
            }
            let did = self.auto_step(j, &mut p, now);
            j.waits = Waits::Nothing;
            match did {
                Did::Wait(w) => {
                    j.waits = w;
                    return false;
                }
                Did::End => return true,
                Did::Done => {}
                Did::Failed(why) => {
                    log::warn!("automation {}: a step did not work: {why}", j.id);
                    j.failed.push(why);
                }
            }
            (j.at, j.yes) = (j.at + 1, false);
        }
    }

    fn auto_step(&mut self, j: &Job, p: &mut Part, now: u64) -> Did {
        let device = (p.kind == "device" || p.kind == "camera").then(|| self.home.device(&p.id)).flatten();
        if matches!(p.kind.as_str(), "device" | "camera") {
            let ready = self.is_online() && !self.home.rooms.is_empty();
            if !ready || device.as_ref().is_some_and(|d| !d.available) {
                let until = match j.waits {
                    Waits::Home(t) => t,
                    _ => now + if now < self.started + EARLY_MS { EARLY_MS } else { LATE_MS },
                };
                if now < until && self.settings.paired() {
                    return Did::Wait(Waits::Home(until));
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
            let mut c = Card::new(&yes_key(j.id), "lock-open-variant-outline", notes::ORANGE, &question, &format!("\"{}\" wants to do this.", j.title));
            c.buttons = vec![(word.into(), Then::Auto(j.id, true)), ("No".into(), Then::Auto(j.id, false))];
            (c.seconds, c.closes, c.sound) = (None, false, notes::Sound::Reminder);
            notes::show(c);
            return Did::Wait(Waits::Yes(now + YES_MS));
        }
        if j.keeps {
            let kept = undo::before(p, self.facts.as_deref(), device.as_ref());
            if let Some(a) = self.auto.active.iter_mut().find(|a| a.rule.id == j.id && a.over.is_none()).filter(|_| !kept.is_empty()) {
                undo::keep(&mut a.kept, kept);
                self.save_active();
            }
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
                        let found = if id == 0 { Some((STANDARD.to_string(), Levels::default())) } else { self.settings.presets.iter().find(|p| p.id == id && p.way == way).map(|p| (p.name.clone(), p.levels)) };
                        let Some((name, levels)) = found else { return Did::Failed("The picture preset was deleted".into()) };
                        (Wish::Preset(monitor, way, name, Some(levels)), levels)
                    }
                };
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
                let Some(a) = PcAction::read(&p.is, &serde_json::Value::Null).filter(|a| a.counts_down()) else { return Did::Failed("This version does not know a step".into()) };
                let warn = number.clamp(1.0, 60.0) as u64;
                self.announce_power(Plan::new(a, &serde_json::json!({ "warn": warn }), now, 0));
                Did::Done
            }
            CANCEL => {
                self.cancel_power(&p.is);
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
            "stop" => Did::End,
            _ => Did::Failed("This version does not know a step".into()),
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
        let settles = j.steps.get(j.at).is_some_and(|p| matches!(p.kind.as_str(), "output" | "input"));
        // (the next tick goes on)
        j.waits = Waits::Until(if settles && error.is_none() { now + SOUND_MS } else { now });
        j.failed.extend(error);
    }

    /// True if the answer was for a step of an automation.
    pub(super) fn auto_answered(&mut self, seq: u64, ok: bool, message: &str) -> bool {
        let Some(i) = self.auto.jobs.iter().position(|j| matches!(j.waits, Waits::Answer(s, _) if s == seq)) else { return false };
        let (id, name) = self.auto.jobs[i].steps.get(self.auto.jobs[i].at).map(|p| (p.id.clone(), p.name.clone())).unwrap_or_default();
        let name = self.home.device(&id).map_or(name, |d| self.name_of(&id, &d));
        let j = &mut self.auto.jobs[i];
        if !ok {
            j.failed.push(format!("{name}: {}", if message.is_empty() { "Home Assistant could not do that" } else { message.trim_end_matches('.') }));
        }
        j.waits = Waits::Until(0);
        true
    }

    /// "Unlock the front door?" was answered.
    pub(super) fn auto_allowed(&mut self, id: u32, yes: bool) {
        if let Some(j) = self.auto.jobs.iter_mut().find(|j| j.id == id && matches!(j.waits, Waits::Yes(_))) {
            (j.yes, j.waits) = (yes, if yes { Waits::Nothing } else { Waits::Until(0) });
        }
    }

    // ---------------------------------------------------------------- test hooks

    /// "locked", "unlocked", "idle:12", "full", "clear", "runs:Game", "front:Game", "closed:Game".
    pub(super) fn pretend(&mut self, what: &str) {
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

fn yes_key(id: u32) -> String {
    format!("auto:{id}")
}

/// Which step of the user's the `at`th of the expanded ones is.
fn expand_place(steps: &[Part], at: usize) -> usize {
    let mut n = 0;
    for (i, p) in steps.iter().enumerate() {
        n += expand(std::slice::from_ref(p)).len();
        if at < n {
            return i;
        }
    }
    steps.len()
}
