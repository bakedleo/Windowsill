//! Buttons that the user put together: running them, and their editor in Settings > Popup.

use crate::app::designer::renew;
use crate::app::state::{App, NOTE_MS, RAN_MS};
use crate::app::ui::{q, s, UiAct};
use crate::app::{cards, panel, sys};
use crate::{SettingsWindow, StepRow};
use slint::{Model, ModelRc, SharedString, VecModel};
use windowsill::core::button::{self, choices, count, is_button, Button, Choice, Mark, Number, Run, Step, Waits, MOST_STEPS};
use windowsill::core::home::number;
use windowsill::core::limit::typed;
use windowsill::core::pc::is_own;
use windowsill::core::protocol::{Device, Mode};
use windowsill::core::risk;
use windowsill::core::tiles::{Size, Tile};

/// A device that says nothing for this long is not waited for: some scripts take minutes.
const ANSWER_MS: u64 = 8000;

#[derive(Default)]
pub struct Editor {
    /// The button that is being edited.
    pub open: Option<String>,
    /// What is wrong with the number typed for a step.
    note: (usize, String),
}

/// What the editor asks for. Numbers are the step, and the place in a list.
#[derive(Debug, Clone)]
pub enum Edit {
    New,
    Open,
    Close,
    Renamed,
    Device(usize, usize),
    Does(usize, usize),
    Value(usize, String),
    Move(usize, bool),
    Remove(usize),
    Add,
    AddWait,
    Stop(bool),
    Delete,
}

impl Edit {
    /// Test hook: "new", "add", "device,0,3", "value,0,50".
    pub fn read(text: &str) -> Edit {
        let part: Vec<&str> = text.split(',').collect();
        let n = |i: usize| part.get(i).and_then(|p| p.parse().ok()).unwrap_or(0);
        match part[0] {
            "new" => Edit::New,
            "open" => Edit::Open,
            "add" => Edit::Add,
            "wait" => Edit::AddWait,
            "device" => Edit::Device(n(1), n(2)),
            "does" => Edit::Does(n(1), n(2)),
            "value" => Edit::Value(n(1), part.get(2).unwrap_or(&"").to_string()),
            "up" => Edit::Move(n(1), true),
            "remove" => Edit::Remove(n(1)),
            "delete" => Edit::Delete,
            _ => Edit::Close,
        }
    }
}

pub fn wire(w: &SettingsWindow) {
    let e = |x: Edit| q(UiAct::Button(x));
    let at = |i: i32| i.max(0) as usize;
    w.on_b_new(move || e(Edit::New));
    w.on_b_open(move || e(Edit::Open));
    w.on_b_close(move || e(Edit::Close));
    w.on_b_renamed(move || e(Edit::Renamed));
    w.on_b_device(move |i, to| e(Edit::Device(at(i), at(to))));
    w.on_b_does(move |i, to| e(Edit::Does(at(i), at(to))));
    w.on_b_value(move |i, text| e(Edit::Value(at(i), text.into())));
    w.on_b_move(move |i, up| e(Edit::Move(at(i), up)));
    w.on_b_remove(move |i| e(Edit::Remove(at(i))));
    w.on_b_add(move || e(Edit::Add));
    w.on_b_add_wait(move || e(Edit::AddWait));
    w.on_b_set_stop(move |on| e(Edit::Stop(on)));
    w.on_b_delete(move || e(Edit::Delete));
}

/// Fills in what a step says, with a number that fits. The number it had stays if it can.
fn set(step: &mut Step, c: &Choice) {
    let had = step.value.filter(|_| step.does == c.does);
    (step.does, step.label) = (c.does.clone(), c.label.clone());
    step.value = c.number.as_ref().map(|n| had.filter(|v| (n.min..=n.max).contains(v)).unwrap_or(n.usual));
}

impl App {
    // ---------------------------------------------------------------- as a device

    /// The user's buttons, like the devices of a room.
    pub(super) fn own_buttons(&self) -> (String, Vec<(String, Device)>) {
        ("Your Buttons".into(), self.settings.buttons.iter().filter_map(|b| Some((b.id.clone(), self.button_device(&b.id)?))).collect())
    }

    fn step_words(&self, step: &Step) -> String {
        let d = self.device(&step.device);
        let name = d.as_ref().map(|d| self.name_of(&step.device, d)).unwrap_or_default();
        step.words(&name, d.as_ref())
    }

    /// A button in the shape of a device: its steps are the `modes`, and `on` means at work.
    pub(super) fn button_device(&self, id: &str) -> Option<Device> {
        let b = self.settings.button(id)?;
        let run = self.runs_now.iter().find(|r| r.button.id == id);
        let steps = run.map_or(&b.steps, |r| &r.button.steps);
        let mark = |i: usize| match run.map(|r| r.marks[i]) {
            Some(Mark::Now) => "now",
            Some(Mark::Done) => "done",
            Some(Mark::Failed) => "failed",
            _ => "open",
        };
        Some(Device {
            kind: cards::MACRO.into(),
            name: b.title().into(),
            icon: Some(b.icon.clone()),
            available: true,
            on: Some(run.is_some()),
            text: Some(run.and_then(|r| r.step()).map_or_else(|| count(steps.len()), |s| self.step_words(s))),
            level: run.map(|r| ((r.at + 1) * 100 / steps.len().max(1)).min(100) as u8),
            modes: steps.iter().enumerate().map(|(i, s)| Mode { id: mark(i).into(), name: self.step_words(s) }).collect(),
            ..Default::default()
        })
    }

    /// Whether a button does something risky: "unlocking", and the same as a sentence.
    pub(super) fn button_risk(&self, id: &str) -> Option<(&'static str, String)> {
        self.settings.button(id)?.steps.iter().find_map(|s| {
            let d = self.device(&s.device)?;
            risk::question(&d, "", &s.action()?)?;
            let (word, name) = (risk::risk(&d)?, self.name_of(&s.device, &d));
            Some(match word {
                "unlocking" => (word, format!("It unlocks {name}.")),
                "sleep" => (word, "It puts this PC to sleep.".into()),
                "hibernating" => (word, "It hibernates this PC.".into()),
                "restarting" => (word, "It restarts this PC.".into()),
                "shutting down" => (word, "It shuts this PC down.".into()),
                "signing out" => (word, "It signs you out of Windows.".into()),
                _ => (word, format!("It opens {name}.")),
            })
        })
    }

    // ---------------------------------------------------------------- at work

    pub(super) fn press_button(&mut self, id: &str, stop: bool) {
        if stop {
            return self.runs_now.retain(|r| r.button.id != id);
        }
        let Some(b) = self.settings.button(id).filter(|_| !self.runs_now.iter().any(|r| r.button.id == id)).cloned() else {
            return;
        };
        if b.steps.is_empty() {
            return self.tell(&b, "This button has no steps yet.".into());
        }
        log::info!("a button with {}", count(b.steps.len()));
        self.runs_now.push(Run::new(b));
        self.go_on(id);
    }

    /// In the popup if it is open, else as a Windows notification.
    fn tell(&mut self, b: &Button, text: String) {
        if panel::is_open() {
            self.note = Some((format!("{}: {text}", b.title()), sys::mono_ms() + NOTE_MS));
        } else {
            let (title, launch) = (b.title().to_string(), format!("device:{}", b.id));
            self.report(&title, &text, &launch);
        }
    }

    /// Does the next steps, up to one that takes a while.
    fn go_on(&mut self, id: &str) {
        while let Some(i) = self.runs_now.iter().position(|r| r.button.id == id) {
            let Some(step) = self.runs_now[i].step().cloned() else {
                let run = self.runs_now.remove(i);
                match run.trouble() {
                    Some(text) => {
                        log::info!("a button did not do all it should");
                        self.tell(&run.button, text);
                    }
                    None => self.ran = Some((id.into(), sys::mono_ms() + RAN_MS)),
                }
                return;
            };
            let now = sys::mono_ms();
            if step.is_wait() {
                self.runs_now[i].waits = Waits::Until(now + step.ms());
                return;
            }
            let d = self.device(&step.device);
            let who = d.as_ref().map_or(step.name.clone(), |d| self.name_of(&step.device, d));
            let fail = |why: &str| Some((who.clone(), why.to_string()));
            let error = match (step.action(), d) {
                _ if !step.is_chosen() => Some((format!("Step {}", self.runs_now[i].at + 1), "nothing is chosen".to_string())),
                (None, _) => fail("this version does not know the command"),
                (_, None) => fail("no longer shared with this PC"),
                (_, Some(d)) if !d.available => fail("not available"),
                (Some(a), _) if is_own(&step.device) => {
                    self.act(&step.device, a);
                    None
                }
                (Some(a), _) => match self.ask_home(&step.device, a) {
                    Some(seq) => {
                        self.runs_now[i].waits = Waits::Answer { seq, until: now + ANSWER_MS };
                        return;
                    }
                    None => fail("Home Assistant is not reached"),
                },
            };
            self.runs_now[i].over(error);
        }
    }

    /// True if the answer was for a step of a button.
    pub(super) fn button_answered(&mut self, seq: u64, ok: bool, message: &str) -> bool {
        let Some(i) = self.runs_now.iter().position(|r| matches!(r.waits, Waits::Answer { seq: s, .. } if s == seq)) else {
            return false;
        };
        let error = (!ok).then(|| {
            let step = self.runs_now[i].step().cloned().unwrap_or_default();
            let who = self.device(&step.device).map_or(step.name.clone(), |d| self.name_of(&step.device, &d));
            (who, if message.is_empty() { "Home Assistant could not do that".into() } else { message.to_string() })
        });
        self.runs_now[i].over(error);
        let id = self.runs_now[i].button.id.clone();
        self.go_on(&id);
        true
    }

    /// The connection is gone: nothing more is heard about the steps that wait for an answer.
    pub(super) fn buttons_offline(&mut self) {
        let waiting: Vec<u64> = self.runs_now.iter().filter_map(|r| if let Waits::Answer { seq, .. } = r.waits { Some(seq) } else { None }).collect();
        for seq in waiting {
            self.button_answered(seq, false, "the connection broke off");
        }
    }

    pub(super) fn buttons_tick(&mut self, now: u64) {
        let due = |r: &&mut Run| matches!(r.waits, Waits::Until(t) | Waits::Answer { until: t, .. } if now >= t);
        let mut ids = vec![];
        for r in self.runs_now.iter_mut().filter(due) {
            r.over(None);
            ids.push(r.button.id.clone());
        }
        if !ids.is_empty() {
            ids.iter().for_each(|id| self.go_on(id));
            self.refresh();
        }
    }

    // ---------------------------------------------------------------- the editor

    /// Opens the editor, with the tile of the button chosen behind it.
    pub(super) fn edit_button(&mut self, id: &str) {
        if self.settings.button(id).is_some() {
            self.editor = Editor { open: Some(id.into()), ..Default::default() };
            self.choose_tile(id);
            self.refresh();
        }
    }

    /// The devices to choose from, with what each can do; those of the steps too that are no longer here.
    fn devices_for_steps(&self, b: &Button) -> Vec<(String, String, Vec<Choice>)> {
        let mut out = vec![];
        let mut rooms = self.by_room();
        // (this PC comes last here)
        let own = rooms.iter().take_while(|r| r.0 == "This PC" || r.1.iter().any(|(id, _)| is_own(id))).count();
        rooms.rotate_left(own);
        for (room, devices) in rooms {
            for (id, d) in devices {
                let c = choices(&d);
                if !c.is_empty() {
                    let name = self.name_of(&id, &d);
                    let label = if name.to_lowercase().starts_with(&room.to_lowercase()) { name } else { format!("{name} ({room})") };
                    out.push((id, label, c));
                }
            }
        }
        for s in b.steps.iter().filter(|s| !s.device.is_empty()) {
            if !out.iter().any(|o| o.0 == s.device) {
                out.push((s.device.clone(), format!("{} (not here)", s.name), vec![]));
            }
        }
        out
    }

    /// What a step can do, with what it says now even if the device does not offer that at the moment.
    fn step_choices(step: &Step, all: &[(String, String, Vec<Choice>)]) -> Vec<Choice> {
        let mut c = all.iter().find(|a| a.0 == step.device).map(|a| a.2.clone()).unwrap_or_default();
        if !step.does.is_empty() && !step.is_wait() && !c.iter().any(|c| c.does == step.does) {
            c.push(Choice { does: step.does.clone(), label: step.label.clone(), number: None });
        }
        c
    }

    pub(super) fn fill_editor(&self, w: &SettingsWindow) {
        let b = self.editor.open.as_ref().and_then(|id| self.settings.button(id));
        w.set_b_editing(b.is_some());
        let Some(b) = b else { return };
        if w.get_b_name() != b.name.as_str() {
            w.set_b_name(s(&b.name));
        }
        w.set_b_icon(self.icon_image(&b.icon));
        w.set_b_stop(b.stop);
        w.set_b_full(b.steps.len() >= MOST_STEPS);
        w.set_b_risk(s(&self.button_risk(&b.id).map(|r| format!("{} So it asks before it runs.", r.1)).unwrap_or_default()));
        let all = self.devices_for_steps(b);
        let names: Vec<SharedString> = std::iter::once(s("Choose a Device")).chain(all.iter().map(|a| s(&a.1))).collect();
        renew(w.get_b_devices(), names, |m| w.set_b_devices(m));
        let row = |(i, step): (usize, &Step)| {
            let c = Self::step_choices(step, &all);
            let does = c.iter().position(|c| c.does == step.does);
            let number_of = if step.is_wait() { Some(Step::waits()) } else { does.and_then(|i| c[i].number.clone()) };
            StepRow {
                wait: step.is_wait(),
                device: all.iter().position(|a| a.0 == step.device).map_or(0, |i| i as i32 + 1),
                choices: ModelRc::new(VecModel::from(c.iter().map(|c| s(&c.title())).collect::<Vec<_>>())),
                does: does.map_or(-1, |i| i as i32),
                has_value: number_of.is_some(),
                value: s(&step.value.map(number).unwrap_or_default()),
                unit: s(&number_of.map(|n| n.unit).unwrap_or_default()),
                note: s(if self.editor.note.0 == i { &self.editor.note.1 } else { "" }),
            }
        };
        let rows: Vec<StepRow> = b.steps.iter().enumerate().map(row).collect();
        // A list that was opened would close if its line was made anew. And one in which the user has chosen
        // no longer follows its line: when more than a number is different, all lines are made anew.
        let old = w.get_b_steps();
        let kept: Option<Vec<StepRow>> = (old.row_count() == rows.len())
            .then(|| {
                old.iter()
                    .zip(&rows)
                    .map(|(a, b)| {
                        let same = (a.wait, a.device, a.does, a.has_value) == (b.wait, b.device, b.does, b.has_value) && a.choices.iter().eq(b.choices.iter());
                        same.then(|| StepRow { choices: a.choices.clone(), ..b.clone() })
                    })
                    .collect()
            })
            .flatten();
        match kept {
            Some(rows) => renew(old, rows, |m| w.set_b_steps(m)),
            None => w.set_b_steps(ModelRc::new(VecModel::from(rows))),
        }
    }

    /// Name and icon are also on its tile.
    fn button_changed(&mut self) {
        if let Some(b) = self.editor.open.as_ref().and_then(|id| self.settings.button(id)).cloned() {
            for t in self.settings.popup.tiles_mut().filter(|t| t.device == b.id) {
                (t.name, t.icon) = (b.title().into(), Some(b.icon.clone()));
            }
        }
        self.save();
        self.refresh();
    }

    /// The icon picker was used for a button.
    pub(super) fn set_button_icon(&mut self, icon: &str) {
        if let Some(b) = self.edited() {
            b.icon = if icon.is_empty() { button::ICON.into() } else { icon.into() };
        }
        self.button_changed();
    }

    fn edited(&mut self) -> Option<&mut Button> {
        let id = self.editor.open.as_ref()?;
        self.settings.buttons.iter_mut().find(|b| b.id == *id)
    }

    pub fn on_edit(&mut self, w: &SettingsWindow, what: Edit) {
        let all = self.editor.open.as_ref().and_then(|id| self.settings.button(id)).map(|b| self.devices_for_steps(b)).unwrap_or_default();
        self.editor.note = Default::default();
        match what {
            Edit::New => {
                let id = self.settings.new_button();
                let b = self.settings.button(&id).unwrap();
                let t = Tile { device: id.clone(), size: Size::Wide, name: b.title().into(), icon: Some(b.icon.clone()), ..Default::default() };
                self.place_tile(t);
                self.editor.open = Some(id);
            }
            Edit::Open => {
                let id = w.get_d_chosen().to_string();
                self.editor.open = Some(id).filter(|id| is_button(id));
            }
            Edit::Close => self.editor.open = None,
            Edit::Delete => {
                if let Some(id) = self.editor.open.take() {
                    self.runs_now.retain(|r| r.button.id != id);
                    self.settings.buttons.retain(|b| b.id != id);
                    self.forget_tile(&id);
                }
            }
            what => {
                let mut note = String::new();
                let mut at = 0;
                if let Some(b) = self.edited() {
                    match what {
                        Edit::Renamed => b.name = w.get_b_name().into(),
                        Edit::Stop(on) => b.stop = on,
                        Edit::Add if b.steps.len() < MOST_STEPS => b.steps.push(Step::default()),
                        Edit::AddWait if b.steps.len() < MOST_STEPS => b.steps.push(Step::wait(Step::waits().usual)),
                        Edit::Remove(i) if i < b.steps.len() => drop(b.steps.remove(i)),
                        Edit::Move(i, true) if i > 0 && i < b.steps.len() => b.steps.swap(i, i - 1),
                        Edit::Move(i, false) if i + 1 < b.steps.len() => b.steps.swap(i, i + 1),
                        Edit::Device(i, to) => {
                            if let Some(step) = b.steps.get_mut(i) {
                                match to.checked_sub(1).and_then(|n| all.get(n)) {
                                    None => *step = Step::default(),
                                    Some(a) if a.0 == step.device => {}
                                    Some((id, name, c)) => {
                                        // (the same command, if this one has it too)
                                        if let Some(c) = c.iter().find(|c| c.does == step.does).or(c.first()) {
                                            set(step, c);
                                        }
                                        (step.device, step.name) = (id.clone(), name.clone());
                                    }
                                }
                            }
                        }
                        Edit::Does(i, to) => {
                            if let Some(step) = b.steps.get_mut(i) {
                                if let Some(c) = Self::step_choices(step, &all).get(to).filter(|c| c.does != step.does) {
                                    set(step, c);
                                }
                            }
                        }
                        Edit::Value(i, text) => {
                            if let Some(step) = b.steps.get_mut(i) {
                                let range = match step.is_wait() {
                                    true => Some(Step::waits()),
                                    false => Self::step_choices(step, &all).into_iter().find(|c| c.does == step.does).and_then(|c| c.number),
                                };
                                at = i;
                                match (typed(&text), range) {
                                    (Ok(Some(v)), Some(n)) if in_range(v, &n) => step.value = Some(v),
                                    (_, Some(n)) => note = format!("Type {} from {} to {}", if n.whole { "a whole number" } else { "a number" }, number(n.min), number(n.max)),
                                    _ => {}
                                }
                            }
                        }
                        _ => {}
                    }
                }
                self.editor.note = (at, note);
            }
        }
        self.button_changed();
    }
}

fn in_range(v: f64, n: &Number) -> bool {
    (n.min..=n.max).contains(&v) && (!n.whole || v.fract() == 0.0)
}
