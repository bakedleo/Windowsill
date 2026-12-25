//! Settings > Automations: the list, and the editor in which one is put together (core/auto.rs).

use crate::app::auto::TRY;
use crate::app::designer::{model, renew};
use crate::app::state::App;
use crate::app::ui::{hwnd_of, q, s, UiAct, PAGE_AUTO};
use crate::app::{picture, programs, setup, sys};
use crate::{AutoField, AutoGroup, AutoKind, AutoPart, AutoRow, PictureLevels, SettingsWindow};
use serde_json::json;
use slint::{ComponentHandle, Model, SharedString};
use windows::core::w;
use windowsill::core::auto::{find, icon, kinds, End, Field, Part, Rule, Section, World, ANOTHER, MOST_PARTS, MOST_RULES};
use windowsill::core::picture::Way;
use windowsill::core::undo::{self, Kept};

#[derive(Default)]
pub struct Editor {
    /// What is being edited, and what it was.
    draft: Option<Rule>,
    saved: Rule,
    /// The section something is being added to.
    adding: Option<Section>,
    /// What is wrong with something that was typed: where it is, and whether it is said already.
    wrong: Option<(Section, usize, usize, String, bool)>,
    /// Save was pressed, and something is missing.
    missing: bool,
    /// Leaving without saving was asked for.
    leaving: bool,
    /// How the picture was before the sliders moved.
    pub preview: Vec<Kept>,
    /// The one that was removed last, and its place.
    gone: Option<(usize, Rule)>,
    /// What was typed was taken: the fields show it as it is kept.
    taken: i32,
}

#[derive(Debug, Clone)]
pub enum AutoAct {
    /// 0: empty, then for a game, for a sound device, for the evening.
    New(usize),
    Edit(usize),
    On(usize, bool),
    Undo,
    Back,
    Drop,
    Name(String),
    /// Opens or closes the list of what can be added.
    Add(Section),
    Kind(Section, usize),
    Choose(Section, usize, usize, usize),
    /// The same by what is written there.
    Pick(Section, usize, usize, String),
    /// The last one: the field was left.
    Typed(Section, usize, usize, String, bool),
    Day(Section, usize, u8),
    Level(Section, usize, i32, i32),
    Normal(Section, usize),
    Move(Section, usize, bool),
    Out(Section, usize),
    Any(bool),
    End(usize),
    Program(Section, usize, String),
    Save,
    Try,
    Copy,
    Remove,
}

fn section(i: i32) -> Section {
    Section::ALL[(i.max(0) as usize).min(3)]
}

impl AutoAct {
    /// Test hook: "new,1", "kind,0,3", "pick,0,0,0,Night Harbor", "type,0,0,1,22:30".
    pub fn read(text: &str) -> AutoAct {
        let part: Vec<&str> = text.splitn(5, ',').collect();
        let n = |i: usize| part.get(i).and_then(|p| p.parse::<usize>().ok()).unwrap_or(0);
        let at = section(n(1) as i32);
        let last = || part.get(4).unwrap_or(&"").to_string();
        match part[0] {
            "new" => AutoAct::New(n(1)),
            "edit" => AutoAct::Edit(n(1)),
            "on" => AutoAct::On(n(1), n(2) == 1),
            "undo" => AutoAct::Undo,
            "drop" => AutoAct::Drop,
            "name" => AutoAct::Name(part.get(1).unwrap_or(&"").to_string()),
            "add" => AutoAct::Add(at),
            "kind" => AutoAct::Kind(at, n(2)),
            "pick" => AutoAct::Pick(at, n(2), n(3), last()),
            "type" => AutoAct::Typed(at, n(2), n(3), last(), true),
            "day" => AutoAct::Day(at, n(2), n(3) as u8),
            "level" => AutoAct::Level(at, n(2), n(3) as i32, last().parse().unwrap_or(50)),
            "up" => AutoAct::Move(at, n(2), true),
            "out" => AutoAct::Out(at, n(2)),
            "any" => AutoAct::Any(n(1) == 1),
            "end" => AutoAct::End(n(1)),
            "save" => AutoAct::Save,
            "try" => AutoAct::Try,
            "copy" => AutoAct::Copy,
            "remove" => AutoAct::Remove,
            _ => AutoAct::Back,
        }
    }
}

pub fn wire(w: &SettingsWindow) {
    let e = |a: AutoAct| q(UiAct::Auto(a));
    let n = |i: i32| i.max(0) as usize;
    w.on_a_new(move |i| e(AutoAct::New(n(i))));
    w.on_a_edit(move |i| e(AutoAct::Edit(n(i))));
    w.on_a_turn(move |i, on| e(AutoAct::On(n(i), on)));
    w.on_a_undo(move || e(AutoAct::Undo));
    w.on_a_back(move || e(AutoAct::Back));
    w.on_a_drop(move || e(AutoAct::Drop));
    w.on_a_named(move |t| e(AutoAct::Name(t.into())));
    w.on_a_add(move |sec| e(AutoAct::Add(section(sec))));
    w.on_a_kind(move |sec, k| e(AutoAct::Kind(section(sec), n(k))));
    w.on_a_choose(move |sec, r, f, to| e(AutoAct::Choose(section(sec), n(r), n(f), n(to))));
    w.on_a_typed(move |sec, r, f, t, left| e(AutoAct::Typed(section(sec), n(r), n(f), t.into(), left)));
    w.on_a_day(move |sec, r, d| e(AutoAct::Day(section(sec), n(r), d.clamp(0, 6) as u8)));
    w.on_a_level(move |sec, r, which, v| e(AutoAct::Level(section(sec), n(r), which, v)));
    w.on_a_normal(move |sec, r| e(AutoAct::Normal(section(sec), n(r))));
    w.on_a_move(move |sec, r, up| e(AutoAct::Move(section(sec), n(r), up)));
    w.on_a_out(move |sec, r| e(AutoAct::Out(section(sec), n(r))));
    w.on_a_set_any(move |i| e(AutoAct::Any(i == 1)));
    w.on_a_set_end(move |i| e(AutoAct::End(n(i))));
    w.on_a_save(move || e(AutoAct::Save));
    w.on_a_try(move || e(AutoAct::Try));
    w.on_a_copy(move || e(AutoAct::Copy));
    w.on_a_remove(move || e(AutoAct::Remove));
}

/// What should be known about a part.
fn hint(p: &Part, sec: Section, w: &World) -> &'static str {
    match (sec, p.kind.as_str(), p.is.as_str()) {
        (Section::When, "program", "running") => "From its start until it closes, also while you use another window.",
        (Section::When, "program", "front") => "Only while you use it. Switching to another window counts as over.",
        (Section::When, "idle", _) => "No key and no mouse. A movie or a game that is full-screen does not count.",
        (Section::Then | Section::After, "power", _) => "The warning has Delay 30 Min, Cancel and Now.",
        (Section::Then | Section::After, "device", _) if p.question(w).is_some() => "A notification asks you first. It never happens without your click.",
        (Section::Then | Section::After, "nvidia" | "windows", _) if p.preset.is_none() => "The real monitor changes while you move the sliders.",
        _ => "",
    }
}

const ENDS: [End; 3] = [End::Back, End::Leave, End::Then];

impl App {
    // ---------------------------------------------------------------- the page

    pub(super) fn fill_autos(&mut self, w: &SettingsWindow) {
        let world = self.world();
        let rows: Vec<AutoRow> = self
            .settings
            .rules
            .iter()
            .map(|r| {
                let first = r.when.first().map_or("robot-outline", |p| icon(Section::When, p));
                let (state, bad) = match self.auto.results.get(&r.id) {
                    Some((text, true)) if self.auto_at_work(r.id) => (format!("At work now, but not all of it worked. {text}"), true),
                    _ if self.auto_at_work(r.id) => ("At work now".to_string(), false),
                    Some((text, bad)) => (if *bad { format!("The last time: {text}") } else { text.clone() }, *bad),
                    None => (String::new(), false),
                };
                AutoRow { icon: self.icon_image(first), name: s(r.title()), text: s(&r.sentence(&world)), on: r.on, now: self.auto_at_work(r.id), state: s(&state), bad }
            })
            .collect();
        renew(w.get_a_rows(), rows, |r| w.set_a_rows(r));
        let e = &self.auto.editor;
        w.set_a_gone(s(&e.gone.as_ref().map(|g| g.1.title().to_string()).unwrap_or_default()));
        w.set_a_full(self.settings.rules.len() >= MOST_RULES);
        w.set_a_editing(e.draft.is_some());
        let Some(r) = &e.draft else { return };
        if w.get_a_name() != r.name.as_str() {
            w.set_a_name(s(&r.name));
        }
        let gap = r.gap();
        w.set_a_sentence(s(&r.sentence(&world)));
        w.set_a_missing(s(match &e.wrong {
            Some((.., text, true)) => text,
            _ => gap.filter(|_| e.missing).unwrap_or(""),
        }));
        w.set_a_is_new(r.id == 0);
        w.set_a_leaving(e.leaving);
        w.set_a_any(r.any as i32);
        w.set_a_end(ENDS.iter().position(|x| *x == r.end).unwrap_or(0) as i32);
        w.set_a_ends(r.ends());
        w.set_a_taken(e.taken);
        let tries = self.auto_tries();
        w.set_a_trying(tries.is_some());
        w.set_a_said(s(&match (tries, self.auto.results.get(&TRY)) {
            (Some((_, true)), _) => "Putting everything back".into(),
            (Some((Some(i), _)), _) => format!("Step {} of {}", (i + 1).min(r.then.len()), r.then.len()),
            (Some(_), _) => "Done".into(),
            (None, Some((text, true))) => format!("Not all of it worked. {text}"),
            _ => String::new(),
        }));
        w.set_a_adding(e.adding.map_or(-1, |a| Section::ALL.iter().position(|x| *x == a).unwrap_or(0) as i32));
        if let Some(sec) = e.adding {
            let mut groups: Vec<(&str, Vec<AutoKind>)> = vec![];
            for (i, k) in kinds(sec).iter().enumerate() {
                let kind = AutoKind { index: i as i32, label: s(k.label), icon: self.icon_image(k.icon) };
                match groups.last_mut().filter(|g| g.0 == k.group) {
                    Some(g) => g.1.push(kind),
                    None => groups.push((k.group, vec![kind])),
                }
            }
            let old = w.get_a_groups();
            if old.row_count() != groups.len() || !old.iter().zip(&groups).all(|(o, g)| o.title == g.0 && o.kinds.iter().map(|k| k.label).eq(g.1.iter().map(|k| k.label.clone()))) {
                w.set_a_groups(model(groups.into_iter().map(|(t, k)| AutoGroup { title: s(t), kinds: model(k) }).collect()));
            }
        }
        let now = tries.and_then(|t| t.0);
        for (i, sec) in Section::ALL.into_iter().enumerate() {
            let new: Vec<AutoPart> = r.part(sec).iter().enumerate().map(|(n, p)| self.auto_part(p, sec, n, &world, now)).collect();
            let old = [w.get_a_when(), w.get_a_ifs(), w.get_a_then(), w.get_a_after()][i].clone();
            let new = if old.row_count() == new.len() { old.iter().zip(new).map(|(o, n)| keep(o, n)).collect() } else { new };
            renew(old, new, |m| match sec {
                Section::When => w.set_a_when(m),
                Section::Ifs => w.set_a_ifs(m),
                Section::Then => w.set_a_then(m),
                Section::After => w.set_a_after(m),
            });
        }
    }

    fn auto_part(&self, p: &Part, sec: Section, n: usize, world: &World, now: Option<usize>) -> AutoPart {
        let e = &self.auto.editor;
        let wrong = e.wrong.as_ref().filter(|w| w.0 == sec && w.1 == n && w.4);
        let fields = p
            .fields(sec, world)
            .into_iter()
            .map(|f| {
                let mut out = AutoField { kind: 0, text: s(""), choices: model(vec![]), index: 0, unit: s(""), days: model(vec![]) };
                match f {
                    Field::Word(t) => out.text = s(&t),
                    Field::Choice { all, now, .. } => {
                        (out.kind, out.index) = (1, now as i32);
                        out.choices = model(all.iter().map(|a| s(&a.1)).collect::<Vec<SharedString>>());
                        out.text = out.choices.row_data(now).unwrap_or_default();
                    }
                    Field::Number { value, unit, .. } => {
                        out.kind = 2;
                        out.text = s(&value.map(windowsill::core::home::number).unwrap_or_default());
                        out.unit = s(&unit);
                    }
                    Field::Time { value, .. } => (out.kind, out.text) = (3, s(&value)),
                    Field::Text { value, hint } => (out.kind, out.text, out.unit) = (4, s(&value), s(hint)),
                    Field::Days(d) => {
                        out.kind = 5;
                        out.days = model((0..7u8).map(|i| d.contains(&i)).collect());
                    }
                }
                out
            })
            .collect();
        let l = p.levels.unwrap_or_default();
        AutoPart {
            icon: self.icon_image(icon(sec, p)),
            fields: model(fields),
            hint: s(hint(p, sec, world)),
            wrong: s(wrong.map_or("", |w| w.3.as_str())),
            levels: p.way().is_some() && p.preset.is_none() && matches!(sec, Section::Then | Section::After),
            nvidia: p.way() == Some(Way::Nvidia),
            now: PictureLevels { brightness: l.brightness as i32, contrast: l.contrast as i32, gamma: (l.gamma * 100.0).round() as i32, vibrance: l.vibrance as i32, ..Default::default() },
            busy: sec == Section::Then && now == Some(n),
        }
    }

    // ---------------------------------------------------------------- what is done there

    pub(super) fn set_auto(&mut self, a: AutoAct) {
        let world = self.world();
        if !matches!(a, AutoAct::Back) {
            self.auto.editor.leaving = false;
        }
        match a {
            AutoAct::New(which) if self.settings.rules.len() < MOST_RULES => {
                let r = Rule { on: true, ..template(which, &world) };
                self.open_rule(r.clone(), if which == 0 { r } else { Rule::default() });
                self.auto.editor.adding = (which == 0).then_some(Section::When);
            }
            AutoAct::Edit(i) => {
                if let Some(r) = self.settings.rules.get(i).cloned() {
                    self.open_rule(r.clone(), r);
                }
            }
            AutoAct::On(i, on) => {
                if let Some(r) = self.settings.rules.get_mut(i) {
                    r.on = on;
                    let (id, r) = (r.id, r.clone());
                    self.auto.results.remove(&id);
                    self.auto_leave(id);
                    self.save();
                    self.auto_again(&r, false, vec![]);
                }
            }
            AutoAct::Undo => {
                if let Some((i, r)) = self.auto.editor.gone.take() {
                    self.settings.rules.insert(i.min(self.settings.rules.len()), r.clone());
                    self.save();
                    self.auto_again(&r, false, vec![]);
                }
            }
            AutoAct::Back => {
                let e = &mut self.auto.editor;
                if e.draft.as_ref().is_some_and(|d| *d != e.saved && !d.is_empty()) {
                    e.leaving = true;
                } else {
                    self.close_editor();
                }
            }
            AutoAct::Drop => self.close_editor(),
            AutoAct::Save => self.save_rule(&world),
            AutoAct::Try => {
                if self.auto_tries().is_some() {
                    self.auto_try_stop();
                } else if self.is_ready() {
                    let r = self.auto.editor.draft.clone().unwrap_or_default();
                    let preview = std::mem::take(&mut self.auto.editor.preview);
                    self.auto_try(&r, preview);
                }
            }
            AutoAct::Copy => {
                if let Some(d) = &mut self.auto.editor.draft {
                    (d.id, d.name) = (0, format!("{} (copy)", d.title()));
                    self.auto.editor.saved = Rule::default();
                }
            }
            AutoAct::Remove => {
                if let Some(id) = self.auto.editor.draft.as_ref().map(|d| d.id) {
                    if let Some(i) = self.settings.rules.iter().position(|r| r.id == id) {
                        self.auto_leave(id);
                        self.auto.editor.gone = Some((i, self.settings.rules.remove(i)));
                        self.save();
                    }
                }
                self.close_editor();
            }
            a => self.edit_rule(a, &world),
        }
        self.set_ears();
        self.refresh();
    }

    fn open_rule(&mut self, r: Rule, saved: Rule) {
        self.auto.results.remove(&TRY);
        self.auto.editor = Editor { draft: Some(r), saved, preview: std::mem::take(&mut self.auto.editor.preview), ..Default::default() };
    }

    fn close_editor(&mut self) {
        self.auto_try_stop();
        let e = &mut self.auto.editor;
        self.auto.editor = Editor { preview: std::mem::take(&mut e.preview), gone: e.gone.take(), ..Default::default() };
        self.end_preview();
    }

    /// Whether nothing is missing. Else it says what.
    fn is_ready(&mut self) -> bool {
        let e = &mut self.auto.editor;
        if let Some(w) = &mut e.wrong {
            w.4 = true;
            return false;
        }
        e.missing = e.draft.as_ref().is_some_and(|d| d.gap().is_some());
        !e.missing
    }

    fn save_rule(&mut self, world: &World) {
        if !self.is_ready() {
            return;
        }
        let Some(mut r) = self.auto.editor.draft.clone() else { return };
        self.auto_try_stop();
        if r.name.trim().is_empty() {
            let words = r.when[0].words(Section::When, world);
            let mut c = words.chars();
            r.name = c.next().map(|f| f.to_uppercase().chain(c).take(60).collect()).unwrap_or_default();
        }
        r.name = r.name.trim().to_string();
        let mut kept = self.auto_keeps(r.id);
        let was_at_work = self.auto_at_work(r.id) && r.id != 0;
        match self.settings.rules.iter().position(|o| o.id == r.id) {
            Some(i) => {
                // (what is on or off may have been changed in the list only)
                r.on = self.settings.rules[i].on;
                self.auto_leave(r.id);
                self.settings.rules[i] = r.clone();
            }
            None => {
                r.id = self.settings.add_rule(r.clone());
            }
        }
        self.auto.results.remove(&r.id);
        self.save();
        let mut preview = std::mem::take(&mut self.auto.editor.preview);
        preview.retain(|p| !kept.iter().any(|k| k.key == p.key));
        if !preview.is_empty() {
            self.auto_put_back(Some(&r), preview.clone());
            kept.extend(preview);
        }
        self.auto_again(&r, was_at_work, kept);
        self.close_editor();
    }

    fn edit_rule(&mut self, a: AutoAct, world: &World) {
        let Some(mut d) = self.auto.editor.draft.take() else { return };
        let a = match a {
            AutoAct::Pick(sec, row, field, label) => match d.part(sec).get(row).and_then(|p| p.fields(sec, world).into_iter().nth(field)) {
                Some(Field::Choice { all, .. }) => AutoAct::Choose(sec, row, field, all.iter().position(|a| a.1 == label).unwrap_or(0)),
                _ => AutoAct::Name(d.name.clone()),
            },
            a => a,
        };
        let e = &mut self.auto.editor;
        // (a list that is open for a section closes with the next change elsewhere)
        let typing = matches!(a, AutoAct::Typed(..) | AutoAct::Name(_));
        if !typing {
            if !matches!(a, AutoAct::Add(_)) {
                e.adding = None;
            }
            if !matches!(a, AutoAct::Add(_) | AutoAct::Day(..) | AutoAct::Level(..)) {
                e.wrong = None;
            }
        }
        match a {
            AutoAct::Name(n) => d.name = n.chars().take(80).collect(),
            AutoAct::Add(sec) => e.adding = if e.adding == Some(sec) { None } else { Some(sec) },
            AutoAct::Kind(sec, i) => {
                if let Some(k) = kinds(sec).get(i).filter(|_| d.part(sec).len() < MOST_PARTS) {
                    d.part_mut(sec).push(Part::new(k, sec, world));
                }
            }
            AutoAct::Choose(sec, row, field, to) => {
                if let Some(p) = d.part_mut(sec).get_mut(row) {
                    let another = matches!(p.fields(sec, world).get(field), Some(Field::Choice { all, .. }) if all.get(to).is_some_and(|a| a.0 == ANOTHER));
                    if another {
                        self.ask_program(sec, row);
                    }
                    p.choose(sec, world, field, to);
                }
            }
            AutoAct::Typed(sec, row, field, text, left) => {
                if let Some(p) = d.part_mut(sec).get_mut(row) {
                    match p.typed(sec, world, field, &text) {
                        Ok(()) => {
                            if e.wrong.as_ref().is_some_and(|w| (w.0, w.1, w.2) == (sec, row, field)) {
                                e.wrong = None;
                            }
                            e.taken += left as i32;
                        }
                        Err(why) => {
                            let said = left || e.wrong.as_ref().is_some_and(|w| (w.0, w.1, w.2) == (sec, row, field) && w.4);
                            e.wrong = Some((sec, row, field, why, said));
                        }
                    }
                }
            }
            AutoAct::Day(sec, row, day) => {
                if let Some(p) = d.part_mut(sec).get_mut(row) {
                    p.day(day);
                }
            }
            AutoAct::Level(sec, row, which, to) => {
                let data = match which {
                    0 => json!({ "brightness": to }),
                    1 => json!({ "contrast": to }),
                    2 => json!({ "gamma": to as f32 / 100.0 }),
                    _ => json!({ "vibrance": to }),
                };
                if let Some(p) = d.part_mut(sec).get_mut(row) {
                    p.levels = p.levels.unwrap_or_default().changed(&data).or(p.levels);
                    self.preview_picture(p);
                }
            }
            AutoAct::Normal(sec, row) => {
                if let Some(p) = d.part_mut(sec).get_mut(row) {
                    p.levels = Some(Default::default());
                    self.preview_picture(p);
                }
            }
            AutoAct::Move(sec, row, up) => {
                let all = d.part_mut(sec);
                match up {
                    true if row > 0 && row < all.len() => all.swap(row, row - 1),
                    false if row + 1 < all.len() => all.swap(row, row + 1),
                    _ => {}
                }
            }
            AutoAct::Out(sec, row) if row < d.part(sec).len() => drop(d.part_mut(sec).remove(row)),
            AutoAct::Any(any) => d.any = any,
            AutoAct::End(i) => d.end = ENDS[i.min(2)],
            AutoAct::Program(sec, row, name) => {
                if let Some(p) = d.part_mut(sec).get_mut(row).filter(|p| p.kind == "program" && !name.is_empty()) {
                    (p.id, p.name) = (name.clone(), name);
                }
            }
            _ => {}
        }
        self.auto.editor.missing &= d.gap().is_some();
        self.auto.editor.draft = Some(d);
    }

    /// Windows' dialog for a program that does not run now.
    fn ask_program(&self, sec: Section, row: usize) {
        let owner = self.settings_win.as_ref().and_then(|w| hwnd_of(w.window())).map_or(0, |h| h.0 as isize);
        std::thread::spawn(move || match setup::dialog(owner, None, w!("Programs"), w!("*.exe")) {
            Ok(file) => crate::app::ui_queue::post(crate::app::ui_queue::Cmd::Ui(UiAct::Auto(AutoAct::Program(sec, row, programs::name(&file.to_string_lossy()))))),
            // (mostly: cancelled)
            Err(e) => log::info!("no program was chosen: {e}"),
        });
    }

    // ---------------------------------------------------------------- the picture while it is chosen

    fn preview_picture(&mut self, p: &Part) {
        let (Some(way), Some(levels)) = (p.way(), p.levels) else { return };
        undo::keep(&mut self.auto.editor.preview, undo::before(p, self.facts.as_deref(), None));
        let screens = self.facts.as_ref().map(|f| f.screens.as_slice()).unwrap_or_default();
        for m in screens.iter().filter(|m| if p.id.is_empty() { way == Way::Windows || m.nvidia.is_some() } else { m.id == p.id }) {
            picture::later(m.id.clone(), way, levels.values(way));
        }
        self.pictured_at = sys::mono_ms();
    }

    /// The picture as it was, once nobody looks at the sliders any more.
    pub(super) fn end_preview(&mut self) {
        let e = &self.auto.editor;
        if e.preview.is_empty() {
            return;
        }
        let looking = e.draft.is_some() && self.settings_open() && self.settings_win.as_ref().is_some_and(|w| w.get_page() == PAGE_AUTO);
        if !looking {
            let kept = std::mem::take(&mut self.auto.editor.preview);
            self.auto_put_back(None, kept);
        }
    }

    /// Another setup was loaded: none of them is at work any more.
    pub(super) fn leave_autos(&mut self) {
        let ids: Vec<u32> = self.settings.rules.iter().map(|r| r.id).collect();
        ids.into_iter().for_each(|id| self.auto_leave(id));
        self.auto_leave(TRY);
        self.close_editor();
        self.auto.editor.gone = None;
        self.auto.results.clear();
    }
}

/// The lists in a line stay the same if what is in them is: what is open or typed in stays so.
fn keep(old: AutoPart, new: AutoPart) -> AutoPart {
    let kinds = |p: &AutoPart| p.fields.iter().map(|f| f.kind).collect::<Vec<_>>();
    if kinds(&old) != kinds(&new) {
        return new;
    }
    for (i, n) in new.fields.iter().enumerate() {
        let Some(o) = old.fields.row_data(i) else { return new };
        let choices = if o.choices.iter().eq(n.choices.iter()) { o.choices.clone() } else { n.choices.clone() };
        let days = if o.days.iter().eq(n.days.iter()) { o.days.clone() } else { n.days.clone() };
        let n = AutoField { choices, days, ..n };
        if n != o {
            old.fields.set_row_data(i, n);
        }
    }
    AutoPart { fields: old.fields, ..new }
}

/// The first parts of one, to go on from.
fn template(which: usize, w: &World) -> Rule {
    let new = |sec, kind: &str, is: &str| Part::new(find(sec, kind, is), sec, w);
    match which {
        1 => {
            let way = if w.screens.iter().any(|s| s.nvidia.is_some()) { "nvidia" } else { "windows" };
            Rule { when: vec![new(Section::When, "program", "running")], then: vec![new(Section::Then, way, "")], ..Default::default() }
        }
        2 => Rule { when: vec![new(Section::When, "sound", "in")], then: vec![new(Section::Then, "output", "all")], ..Default::default() },
        3 => Rule { when: vec![new(Section::When, "time", "")], then: vec![new(Section::Then, "device", "")], ..Default::default() },
        _ => Rule::default(),
    }
}
