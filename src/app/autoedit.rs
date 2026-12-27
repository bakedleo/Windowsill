//! Settings > Automations: the list, and the editor in which one is put together (core/auto.rs, core/choose.rs).

use crate::app::auto::TRY;
use crate::app::board::BayAct;
use crate::app::designer::{model, renew};
use crate::app::state::App;
use crate::app::ui::{hwnd_of, q, s, UiAct, PAGE_AUTO};
use crate::app::{picture, programs, setup, sys};
use crate::{AutoChip, AutoField, AutoFrame, AutoGroup, AutoKind, AutoLine, AutoRow, MenuItem, PictureLevels, SettingsWindow};
use serde_json::json;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::collections::HashSet;
use windows::core::w;
use windowsill::core::auto::{Again, Group, Join, Part, Place, Rule, Section, Slot, MOST_OPTIONS, MOST_RULES};
use windowsill::core::choose::{devices, icon, kinds, Field, Key, What, World, ANOTHER, BLOCKS};
use windowsill::core::keep::{self, Kept};
use windowsill::core::picture::Way;

/// "Undo" is offered for so long.
const UNDO_MS: u64 = 8000;
/// The space between cards, and the one below what is in a card.
const GAP: i32 = 8;
const PAD: i32 = 10;
/// An edge of an outline that is further on, in another line.
const ON: i32 = -20;

#[derive(Default)]
pub struct Editor {
    /// What is being edited, and what it was.
    draft: Option<Rule>,
    saved: Rule,
    /// The cards that are open.
    open: HashSet<u32>,
    /// The list something is being added to, and what is looked for.
    adding: Option<Place>,
    search: String,
    /// What is looked for among the things to remember, and in which part.
    things: (u32, String),
    /// What is wrong with something that was typed: the part, its field, and whether it is said already.
    wrong: Option<(u32, usize, String, bool)>,
    /// Save was pressed, and something is missing.
    missing: bool,
    /// Leaving without saving was asked for.
    leaving: bool,
    /// How the picture was before the sliders moved.
    pub preview: Vec<Kept>,
    /// What was typed was taken: the fields show it as it is kept.
    taken: i32,
    /// The lines as they are shown, and what is dragged over them to where.
    lines: Vec<At>,
    held: Option<(u32, Option<Target>)>,
    /// The group whose name is being typed.
    naming: Option<usize>,
    gone: Option<Gone>,
}

impl Editor {
    /// No automation is open in it.
    pub fn is_shut(&self) -> bool {
        self.draft.is_none()
    }

    /// What is wrong with what was typed below the Patch Bay.
    pub(super) fn wrong_here(&self, no: u32) -> Option<String> {
        self.wrong.as_ref().filter(|w| w.0 == no && w.3).map(|w| format!("{}.", w.2))
    }

    pub(super) fn is_wrong(&mut self, no: u32, why: &str) {
        self.wrong = Some((no, 0, why.into(), true));
    }

    pub(super) fn is_right(&mut self) {
        self.wrong = None;
    }

    /// Something else was changed since: it cannot be undone any more.
    pub(super) fn gone_is_old(&mut self) {
        self.gone = None;
    }
}

/// What was deleted, until when that can be undone.
struct Gone {
    text: String,
    until: u64,
    what: Before,
}

pub(super) enum Before {
    Draft(Box<Rule>),
    Rule(usize, Box<Rule>),
    /// The last thing that was done on the Patch Bay, which keeps that itself.
    Board,
    /// The groups, and which automation was in which.
    Groups(Vec<Group>, Vec<(u32, String)>),
}

/// What a line of the editor is: a part of an automation, or the way to add one.
#[derive(Clone, Copy)]
struct At {
    kind: i32,
    no: u32,
    place: Place,
    index: usize,
}

/// Where something would go: the line that shows it and how, the list, and the place in it.
type Target = (usize, i32, Place, usize);

/// In the window with all that can be added, the devices are counted from here.
const DEVICES: i32 = 1000;

const CARD: i32 = 0;
const HEADING: i32 = 1;
const ADD: i32 = 2;
const ADD_OPTION: i32 = 3;
const TITLE: i32 = 4;

#[derive(Debug, Clone)]
pub enum AutoAct {
    // the list
    New,
    Edit(usize),
    On(usize, bool),
    Menu(usize, i32),
    NewGroup,
    Shut(usize),
    NameGroup(usize, String),
    GroupMenu(usize, i32),
    Undo,
    /// The Patch Bay instead of the list, and what is done there.
    Board(bool),
    /// It has another width.
    Wide,
    Bay(BayAct),
    // the editor
    Back,
    Drop,
    Name(String),
    Group(usize),
    IsOn(bool),
    Again(usize),
    /// How the triggers belong together.
    Join(usize),
    Fold(u32),
    PartMenu(u32, i32),
    Add(Place),
    /// Adds an option (-1), or removes this one.
    Option(u32, i32),
    Search(String),
    Kind(usize),
    CloseAdd,
    Choose(u32, usize, usize),
    /// The same by what is written there.
    Pick(u32, usize, String),
    /// The last one: the field was left.
    Typed(u32, usize, String, bool),
    Chip(u32, usize, usize),
    Level(u32, i32, i32),
    Normal(u32),
    Program(u32, String),
    Hold(u32),
    Over(usize, bool),
    LetGo,
    Save,
    /// As if this trigger had gone off. 0: the only one.
    Try(u32),
    Stop,
}

impl AutoAct {
    /// The part whose field it changes.
    pub(super) fn part(&self) -> Option<u32> {
        match self {
            AutoAct::Choose(no, ..)
            | AutoAct::Pick(no, ..)
            | AutoAct::Typed(no, ..)
            | AutoAct::Chip(no, ..)
            | AutoAct::Level(no, ..)
            | AutoAct::Normal(no)
            | AutoAct::Program(no, _) => Some(*no),
            _ => None,
        }
    }

    /// The same for another part.
    fn of(mut self, new: u32) -> AutoAct {
        if let AutoAct::Choose(no, ..)
        | AutoAct::Pick(no, ..)
        | AutoAct::Typed(no, ..)
        | AutoAct::Chip(no, ..)
        | AutoAct::Level(no, ..)
        | AutoAct::Normal(no)
        | AutoAct::Program(no, _) = &mut self
        {
            *no = new;
        }
        self
    }

    /// Test hook: "new", "add,0,2", "kind,3", "pick,1,0,Night Harbor", "type,1,0,22:30".
    pub fn read(text: &str) -> AutoAct {
        let part: Vec<&str> = text.splitn(4, ',').collect();
        let n = |i: usize| part.get(i).and_then(|p| p.parse::<i32>().ok()).unwrap_or(0);
        let u = |i: usize| n(i).max(0) as usize;
        let no = n(1).max(0) as u32;
        let t = |i: usize| part.get(i).unwrap_or(&"").to_string();
        match part[0] {
            "new" => AutoAct::New,
            "edit" => AutoAct::Edit(u(1)),
            "on" => AutoAct::On(u(1), n(2) == 1),
            "menu" => AutoAct::Menu(u(1), n(2)),
            "newgroup" => AutoAct::NewGroup,
            "shut" => AutoAct::Shut(u(1)),
            "namegroup" => AutoAct::NameGroup(u(1), t(2)),
            "groupmenu" => AutoAct::GroupMenu(u(1), n(2)),
            "undo" => AutoAct::Undo,
            "board" => AutoAct::Board(n(1) == 1),
            "run" => AutoAct::Bay(BayAct::Run(u(1))),
            "tryit" => AutoAct::Bay(BayAct::Try),
            "addcard" => AutoAct::Bay(BayAct::Add(n(1) == 1)),
            "card" => AutoAct::Bay(BayAct::Kind(u(1))),
            "bayopen" => AutoAct::Bay(BayAct::Open),
            "unplug" => AutoAct::Bay(BayAct::Unplug),
            "delete" => AutoAct::Bay(BayAct::Delete),
            "undoboard" => AutoAct::Bay(BayAct::Undo),
            "redoboard" => AutoAct::Bay(BayAct::Redo),
            "drop" => AutoAct::Drop,
            "name" => AutoAct::Name(t(1)),
            "group" => AutoAct::Group(u(1)),
            "again" => AutoAct::Again(u(1)),
            "join" => AutoAct::Join(u(1)),
            "fold" => AutoAct::Fold(no),
            "part" => AutoAct::PartMenu(no, n(2)),
            "add" => AutoAct::Add(Place { of: no, slot: Slot::of(n(2)) }),
            "option" => AutoAct::Option(no, n(2)),
            "search" => AutoAct::Search(t(1)),
            "kind" => AutoAct::Kind(u(1)),
            "pick" => AutoAct::Pick(no, u(2), t(3)),
            "type" => AutoAct::Typed(no, u(2), t(3), true),
            "chip" => AutoAct::Chip(no, u(2), t(3).parse().unwrap_or(0)),
            "level" => AutoAct::Level(no, n(2), t(3).parse().unwrap_or(50)),
            "save" => AutoAct::Save,
            "try" => AutoAct::Try(no),
            "stop" => AutoAct::Stop,
            _ => AutoAct::Back,
        }
    }
}

pub fn wire(w: &SettingsWindow) {
    let e = |a: AutoAct| q(UiAct::Auto(a));
    let n = |i: i32| i.max(0) as usize;
    let no = |i: i32| i.max(0) as u32;
    w.on_a_new(move || e(AutoAct::New));
    w.on_a_edit(move |i| e(AutoAct::Edit(n(i))));
    w.on_a_turn(move |i, on| e(AutoAct::On(n(i), on)));
    w.on_a_menu(move |i, what| e(AutoAct::Menu(n(i), what)));
    w.on_a_new_group(move || e(AutoAct::NewGroup));
    w.on_a_shut(move |i| e(AutoAct::Shut(n(i))));
    w.on_a_name_group(move |i, t| e(AutoAct::NameGroup(n(i), t.into())));
    w.on_a_group_menu(move |i, what| e(AutoAct::GroupMenu(n(i), what)));
    w.on_a_undo(move || e(AutoAct::Undo));
    w.on_a_wide(move || e(AutoAct::Wide));
    w.on_a_board(move |on| e(AutoAct::Board(on)));
    w.on_a_mouse(move |what, x, y| {
        e(AutoAct::Bay(match what {
            0 => BayAct::Down(x, y),
            1 => BayAct::Move(x, y),
            2 => BayAct::Up(x, y),
            4 => BayAct::Menu(x, y),
            _ => BayAct::Leave,
        }))
    });
    w.on_a_on_shelf(move |i, what, x, y| e(AutoAct::Bay(BayAct::Shelf(n(i), what, x, y))));
    w.on_a_frame(move || e(AutoAct::Bay(BayAct::Frame)));
    w.on_a_join(move |j| e(AutoAct::Join(n(j))));
    w.on_a_bay_add(move |left| e(AutoAct::Bay(BayAct::Add(left))));
    w.on_a_run(move |i| e(AutoAct::Bay(BayAct::Run(n(i)))));
    w.on_a_bay_try(move || e(AutoAct::Bay(BayAct::Try)));
    w.on_a_bay_open(move || e(AutoAct::Bay(BayAct::Open)));
    w.on_a_bay_turn(move |on| e(AutoAct::Bay(BayAct::On(on))));
    w.on_a_bay_ends(move |on| e(AutoAct::Bay(BayAct::Ends(on))));
    w.on_a_bay_only(move |on| e(AutoAct::Bay(BayAct::Only(on))));
    w.on_a_unplug(move || e(AutoAct::Bay(BayAct::Unplug)));
    w.on_a_bay_delete(move || e(AutoAct::Bay(BayAct::Delete)));
    w.on_a_bay_key(move |what| {
        e(AutoAct::Bay(match what {
            0 => BayAct::Undo,
            1 => BayAct::Redo,
            2..=4 => BayAct::Zoom(3 - what),
            _ => BayAct::Pick(what - 10),
        }))
    });
    w.on_a_bay_close(move || e(AutoAct::Bay(BayAct::Close)));
    w.on_a_bay_name(move |no, t| e(AutoAct::Bay(BayAct::Named(no, t.into()))));
    w.on_a_back(move || e(AutoAct::Back));
    w.on_a_drop(move || e(AutoAct::Drop));
    w.on_a_named(move |t| e(AutoAct::Name(t.into())));
    w.on_a_set_group(move |i| e(AutoAct::Group(n(i))));
    w.on_a_set_on(move |on| e(AutoAct::IsOn(on)));
    w.on_a_set_again(move |i| e(AutoAct::Again(n(i))));
    w.on_a_fold(move |i| e(AutoAct::Fold(no(i))));
    w.on_a_part_menu(move |i, what| e(AutoAct::PartMenu(no(i), what)));
    w.on_a_add(move |of, slot| e(AutoAct::Add(Place { of: no(of), slot: Slot::of(slot) })));
    w.on_a_option(move |of, i| e(AutoAct::Option(no(of), i)));
    w.on_a_search(move |t| e(AutoAct::Search(t.into())));
    w.on_a_kind(move |i| e(AutoAct::Kind(n(i))));
    w.on_a_close_add(move || e(AutoAct::CloseAdd));
    w.on_a_choose(move |i, f, to| e(AutoAct::Choose(no(i), n(f), n(to))));
    w.on_a_typed(move |i, f, t, left| e(AutoAct::Typed(no(i), n(f), t.into(), left)));
    w.on_a_chip(move |i, f, c| e(AutoAct::Chip(no(i), n(f), n(c))));
    w.on_a_level(move |i, which, v| e(AutoAct::Level(no(i), which, v)));
    w.on_a_normal(move |i| e(AutoAct::Normal(no(i))));
    w.on_a_hold(move |i| e(AutoAct::Hold(no(i))));
    w.on_a_over(move |i, lower| e(AutoAct::Over(n(i), lower)));
    w.on_a_let_go(move || e(AutoAct::LetGo));
    w.on_a_save(move || e(AutoAct::Save));
    w.on_a_try(move |by| e(AutoAct::Try(no(by))));
    w.on_a_stop(move || e(AutoAct::Stop));
}

/// What was chosen in the window with all that can be added.
pub(super) fn new_part(section: Section, i: usize, w: &World) -> Option<Part> {
    match i.checked_sub(DEVICES as usize) {
        Some(i) => devices(section, w).get(i).map(|d| Part::of_device(section, &d.0, w)),
        None => kinds(section).get(i).map(|k| Part::new(k, section, w)),
    }
}

fn section_of(r: &Rule, no: u32) -> Option<Section> {
    r.place(no).map(|p| p.0.slot.section())
}

fn add_what(section: Section) -> &'static str {
    match section {
        Section::When => "Add Trigger",
        Section::Ifs => "Add Condition",
        Section::Do => "Add Action",
    }
}

/// What stands above a list in a part.
fn heading(p: &Part, slot: Slot) -> String {
    match (p.kind.as_str(), slot) {
        ("any", _) => "Any of These Is True".into(),
        ("not", _) => "None of These Is True".into(),
        ("wait", Slot::Ifs) => "Wait Only If".into(),
        ("same", Slot::OptThen(i)) => format!("Branch {}", i + 1),
        ("repeat", Slot::Ifs) => if p.is == "while" { "While" } else { "Until" }.into(),
        ("repeat", _) => "Actions".into(),
        ("choose", Slot::Other) => "If None Matches".into(),
        (_, Slot::When) => "Triggers".into(),
        (_, Slot::Ifs) => "If".into(),
        (_, Slot::Other) => "Else".into(),
        (_, Slot::OptIfs(i)) => format!("Option {}: If", i + 1),
        _ => "Then".into(),
    }
}

/// What should be known about a part.
fn hint(p: &Part, sec: Section, w: &World) -> &'static str {
    match (sec, p.kind.as_str()) {
        (Section::When, "idle") if p.is != "back" => "Not during a full-screen movie or game.",
        (Section::Do, "power") => "With Delay 30 Min, Cancel and Now.",
        (Section::Do, "device") if p.question(w).is_some() => "A notification asks you first.",
        (Section::Do, "nvidia" | "windows") if p.preset.is_none() => "The monitor shows it while you move the sliders.",
        (Section::Do, "await") => "It goes on after this time at the latest.",
        _ => "",
    }
}

fn item(id: i32, icon: &str, label: &str, red: bool) -> MenuItem {
    MenuItem { id, icon: s(icon), label: s(label), red }
}

/// The lines of an editor, one after the other.
struct Draw<'a> {
    app: &'a App,
    rule: &'a Rule,
    world: &'a World,
    /// The part that is missing something, and what.
    gap: Option<(u32, &'static str)>,
    /// What is being tried out, and what it is in.
    busy: Vec<u32>,
    frames: Vec<AutoFrame>,
    out: Vec<(AutoLine, Vec<AutoFrame>)>,
    at: Vec<At>,
}

impl Draw<'_> {
    /// A line inside of all outlines that are open now. `new`: the last of them begins with it.
    fn line(&mut self, line: AutoLine, at: At, new: bool) {
        let mut frames: Vec<AutoFrame> = self.frames.iter().map(|f| AutoFrame { top: ON, bottom: ON, ..f.clone() }).collect();
        if let Some(f) = frames.last_mut().filter(|_| new) {
            f.top = 0;
        }
        self.out.push((AutoLine { no: at.no as i32, of: at.place.of as i32, slot: at.place.slot.number(), ..line }, frames));
        self.at.push(at);
    }

    /// The innermost outline ends with the last line.
    fn close(&mut self) {
        let depth = self.frames.len();
        self.frames.pop();
        if let Some((line, frames)) = self.out.last_mut() {
            // (those further in that end here too are moved up)
            let inner = frames.iter().skip(depth).filter(|f| f.bottom >= 0).count() as i32;
            for f in frames.iter_mut().skip(depth - 1) {
                f.bottom = if f.bottom < 0 { GAP } else { f.bottom + PAD };
            }
            line.pad_bottom = GAP + inner * PAD + if line.kind == CARD { 0 } else { PAD };
        }
    }

    fn blank(&self) -> AutoLine {
        AutoLine { pad_bottom: GAP, option: -1, ..Default::default() }
    }

    fn list(&mut self, list: &[Part], place: Place) {
        for (index, p) in list.iter().enumerate() {
            self.card(p, place, index, index == 0, index + 1 == list.len());
        }
        let line = AutoLine { kind: ADD, title: s(add_what(place.slot.section())), ..self.blank() };
        self.line(line, At { kind: ADD, no: 0, place, index: list.len() }, false);
    }

    fn card(&mut self, p: &Part, place: Place, index: usize, first: bool, last: bool) {
        let sec = place.slot.section();
        let e = &self.app.auto.editor;
        let (slots, fields) = (p.slots(), p.fields(sec, self.world));
        let hint = hint(p, sec, self.world);
        let folds = !slots.is_empty() || !fields.is_empty() || !hint.is_empty();
        let open = folds && e.open.contains(&p.no);
        let wrong = match (&e.wrong, self.gap) {
            (Some((no, _, text, true)), _) if *no == p.no => text.as_str(),
            (_, Some((no, text))) if no == p.no => text,
            _ => "",
        };
        let l = p.levels.unwrap_or_default();
        let line = AutoLine {
            kind: CARD,
            icon: self.app.icon_image(icon(sec, p)),
            title: s(&p.title(sec, self.world)),
            off: p.off,
            open,
            folds,
            first,
            last,
            fields: model(if open { fields.into_iter().enumerate().map(|(i, f)| self.app.auto_field(p, i, f, self.world)).collect() } else { vec![] }),
            hint: s(hint),
            wrong: s(wrong),
            levels: p.way().is_some() && p.preset.is_none(),
            nvidia: p.way() == Some(Way::Nvidia),
            now: PictureLevels {
                brightness: l.brightness as i32,
                contrast: l.contrast as i32,
                gamma: (l.gamma * 100.0).round() as i32,
                vibrance: l.vibrance as i32,
                ..Default::default()
            },
            held: e.held.as_ref().is_some_and(|h| h.0 == p.no),
            ..self.blank()
        };
        self.frames.push(AutoFrame { block: false, top: 0, bottom: 0, busy: self.busy.contains(&p.no) });
        self.line(line, At { kind: CARD, no: p.no, place, index }, true);
        for slot in slots.into_iter().filter(|_| open) {
            let place = Place { of: p.no, slot };
            // (the two lists of an option are in one outline)
            let (begins, ends) = (p.kind == "same" || !matches!(slot, Slot::OptThen(_)), !matches!(slot, Slot::OptIfs(_)));
            if slot == Slot::Other && p.kind == "choose" {
                self.add_option(p);
            }
            if begins {
                self.frames.push(AutoFrame { block: true, top: 0, bottom: 0, busy: false });
            }
            let option = match slot {
                Slot::OptIfs(i) if p.options.len() > 1 => i as i32,
                Slot::OptThen(i) if p.kind == "same" && p.options.len() > 1 => i as i32,
                _ => -1,
            };
            let line = AutoLine { kind: HEADING, title: s(&heading(p, slot)), option, pad_top: if begins { 4 } else { 0 }, pad_bottom: 4, ..self.blank() };
            self.line(line, At { kind: HEADING, no: 0, place, index: 0 }, begins);
            self.list(p.list(slot).map_or(&[], |l| l), place);
            if ends {
                self.close();
            }
        }
        if p.kind == "same" && open {
            self.add_option(p);
        }
        self.close();
    }

    fn add_option(&mut self, p: &Part) {
        if p.options.len() < MOST_OPTIONS {
            let line = AutoLine { kind: ADD_OPTION, title: s(if p.kind == "same" { "Add Branch" } else { "Add Option" }), ..self.blank() };
            self.line(line, At { kind: ADD_OPTION, no: 0, place: Place { of: p.no, slot: Slot::OptIfs(p.options.len()) }, index: 0 }, false);
        }
    }
}

impl App {
    // ---------------------------------------------------------------- the page

    pub(super) fn fill_autos(&mut self, w: &SettingsWindow) {
        let now = sys::mono_ms();
        let e = &mut self.auto.editor;
        e.gone = e.gone.take().filter(|g| now < g.until);
        w.set_a_gone(s(e.gone.as_ref().map_or("", |g| &g.text)));
        let names: Vec<SharedString> = std::iter::once(s("No Group")).chain(self.settings.groups.iter().map(|g| s(&g.name))).collect();
        w.set_a_group_names(same_model(w.get_a_group_names(), model(names)));
        w.set_a_editing(self.auto.editor.draft.is_some());
        w.set_a_patch_bay(self.settings.patch_bay);
        w.set_a_full(self.settings.rules.len() >= MOST_RULES);
        match self.auto.editor.draft.take() {
            Some(r) => {
                self.auto.editor.draft = Some(r.clone());
                self.fill_rule(w, &r);
            }
            None if self.settings.patch_bay => self.fill_board(w),
            None => self.fill_list(w),
        }
    }

    fn fill_list(&self, w: &SettingsWindow) {
        let groups = &self.settings.groups;
        let mut rows = vec![];
        let here = |g: Option<&str>| -> Vec<usize> {
            let known = |name: &str| groups.iter().any(|g| g.name == name);
            self.settings.rules.iter().enumerate().filter(|(_, r)| if known(&r.group) { g == Some(r.group.as_str()) } else { g.is_none() }).map(|(i, _)| i).collect()
        };
        for (i, g) in groups.iter().enumerate() {
            let all = here(Some(&g.name));
            rows.push(AutoRow {
                header: true,
                index: i as i32,
                name: s(&g.name),
                count: all.len() as i32,
                shut: g.shut,
                naming: self.auto.editor.naming == Some(i),
                can_rise: i > 0,
                ..Default::default()
            });
            if !g.shut {
                rows.extend(self.auto_rows(&all));
            }
        }
        let rest = here(None);
        if !groups.is_empty() && !rest.is_empty() {
            rows.push(AutoRow { header: true, index: -1, name: s("No Group"), count: rest.len() as i32, ..Default::default() });
        }
        rows.extend(self.auto_rows(&rest));
        renew(w.get_a_rows(), rows, |r| w.set_a_rows(r));
        let mut items = vec![item(0, "\u{E70F}", "Edit", false), item(1, "\u{E8C8}", "Duplicate", false)];
        if !groups.is_empty() {
            items.extend(groups.iter().enumerate().map(|(i, g)| item(11 + i as i32, "\u{E8DE}", &format!("Move to {}", g.name), false)));
            items.push(item(10, "\u{E8DE}", "Move to No Group", false));
        }
        items.push(item(2, "\u{E74D}", "Delete", true));
        w.set_a_group_items(same_model(w.get_a_group_items(), model(items)));
    }

    fn auto_rows(&self, all: &[usize]) -> Vec<AutoRow> {
        let row = |(n, i): (usize, &usize)| {
            let r = &self.settings.rules[*i];
            let now = self.auto_at_work(r.id);
            let first = r.when.first().map_or("robot-outline", |p| icon(Section::When, p));
            AutoRow {
                index: *i as i32,
                name: s(r.title()),
                icon: self.icon_image(first),
                last: s(&last(self.auto.last.get(&r.id))),
                state: s(if now {
                    "Running"
                } else if r.on {
                    "On"
                } else {
                    "Off"
                }),
                now,
                on: r.on,
                wrong: s(&match (r.gap(), self.auto.results.get(&r.id)) {
                    (Some((_, gap)), _) => gap.to_string(),
                    (_, Some(t)) => format!("Not all of it worked. {t}"),
                    _ => String::new(),
                }),
                top: n == 0,
                bottom: n + 1 == all.len(),
                ..Default::default()
            }
        };
        all.iter().enumerate().map(row).collect()
    }

    fn fill_rule(&mut self, w: &SettingsWindow, r: &Rule) {
        let world = self.world().of(r);
        let e = &self.auto.editor;
        if w.get_a_name() != r.name.as_str() {
            w.set_a_name(s(&r.name));
        }
        w.set_a_group(self.settings.groups.iter().position(|g| g.name == r.group).map_or(0, |i| i as i32 + 1));
        w.set_a_active(r.on);
        w.set_a_again(Again::ALL.iter().position(|a| *a == r.again).unwrap_or(0) as i32);
        let gap = r.gap().filter(|_| e.missing);
        w.set_a_missing(s(match (&e.wrong, gap) {
            (Some((.., text, true)), _) => text,
            (_, Some((_, text))) => text,
            _ => "",
        }));
        w.set_a_leaving(e.leaving);
        w.set_a_taken(e.taken);
        let tries = self.auto_tries();
        w.set_a_trying(tries.is_some());
        w.set_a_said(s(&match (tries, self.auto.results.get(&TRY)) {
            (None, Some(text)) => format!("Not all of it worked. {text}"),
            _ => String::new(),
        }));
        let triggers = r.when.iter().filter(|p| !p.off).map(|p| item(p.no as i32, "\u{E768}", &format!("As If {}", p.title(Section::When, &world)), false)).collect();
        w.set_a_triggers(same_model(w.get_a_triggers(), model(triggers)));
        self.fill_adding(w, r);

        let busy = tries.filter(|no| *no != 0).map(|no| std::iter::once(no).chain(r.around(no)).collect()).unwrap_or_default();
        let mut d = Draw { app: self, rule: r, world: &world, gap, busy, frames: vec![], out: vec![], at: vec![] };
        for (slot, title) in [(Slot::When, "When"), (Slot::Ifs, "And If"), (Slot::Then, "Then Do")] {
            let place = Place { of: 0, slot };
            let several = slot == Slot::When && r.when.iter().filter(|p| !p.off).count() > 1;
            let join = if several { Join::ALL.iter().position(|j| *j == r.joined()).map_or(0, |i| i as i32 + 1) } else { 0 };
            let line = AutoLine { kind: TITLE, title: s(title), join, pad_top: 14, pad_bottom: 6, ..d.blank() };
            d.line(line, At { kind: TITLE, no: 0, place, index: 0 }, false);
            let all = d.rule;
            d.list(all.list(place).map_or(&[], |l| l), place);
        }
        let (mut lines, at) = (d.out, d.at);
        if let Some((_, Some((i, mark, ..)))) = &e.held {
            if let Some(l) = lines.get_mut(*i) {
                l.0.mark = *mark;
            }
        }
        let lines = lines.into_iter().map(|(l, f)| AutoLine { frames: model(f), ..l }).collect();
        self.auto.editor.lines = at;
        renew_lines(w.get_a_lines(), lines, |m| w.set_a_lines(m));
    }

    /// The window with all that can be added.
    fn fill_adding(&self, w: &SettingsWindow, r: &Rule) {
        let e = &self.auto.editor;
        let Some(place) = e.adding else { return w.set_a_adding(s("")) };
        let sec = place.slot.section();
        self.fill_kinds(w, sec, &e.search, add_what(sec), false, !r.when.is_empty(), &self.world());
    }

    /// The same, for the Patch Bay too. `flat`: without blocks. `triggers`: it can be asked which one it was.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn fill_kinds(&self, w: &SettingsWindow, sec: Section, search: &str, title: &str, flat: bool, triggers: bool, world: &World) {
        let looks_for = search.to_lowercase();
        let found = |text: String| looks_for.split_whitespace().all(|t| text.to_lowercase().contains(t));
        let mut groups: Vec<(&str, Vec<AutoKind>)> = vec![];
        for (i, k) in kinds(sec).iter().enumerate() {
            if !found(format!("{} {}", k.label, k.group)) || k.kind == "trigger" && !triggers || flat && k.group == BLOCKS {
                continue;
            }
            let kind = AutoKind { index: i as i32, label: s(k.label), icon: self.icon_image(k.icon) };
            match groups.last_mut().filter(|g| g.0 == k.group) {
                Some(g) => g.1.push(kind),
                None => groups.push((k.group, vec![kind])),
            }
        }
        // (each device by itself)
        let all = devices(sec, world).into_iter().enumerate().filter(|(_, d)| found(format!("{} home device", d.1)));
        let all: Vec<AutoKind> = all.map(|(i, d)| AutoKind { index: DEVICES + i as i32, label: s(&d.1), icon: self.icon_image(&self.device_icon(&d.0)) }).collect();
        if !all.is_empty() {
            groups.push(("Home Devices", all));
        }
        let old = w.get_a_groups();
        if old.row_count() != groups.len() || !old.iter().zip(&groups).all(|(o, g)| o.title == g.0 && o.kinds.iter().map(|k| k.label).eq(g.1.iter().map(|k| k.label.clone()))) {
            w.set_a_groups(model(groups.into_iter().map(|(t, k)| AutoGroup { title: s(t), kinds: model(k) }).collect()));
        }
        w.set_a_adding(s(title));
    }

    fn device_icon(&self, id: &str) -> String {
        self.home.device(id).map_or(String::new(), |d| self.icon_of(id, &d).to_string())
    }

    pub(super) fn auto_field(&self, p: &Part, no: usize, f: Field, world: &World) -> AutoField {
        let mut out = AutoField { no: no as i32, label: s(f.label), ..Default::default() };
        let mut chips = vec![];
        match f.what {
            What::Choice { all, now, key } => {
                // (devices, programs and monitors come and go)
                let short: usize = all.iter().map(|a| a.1.chars().count() + 5).sum();
                out.pills = !matches!(key, Key::Id | Key::By | Key::Preset) && all.len() < 7 && short < 76;
                (out.kind, out.index) = (1, now as i32);
                out.longest = s(all.iter().map(|a| a.1.as_str()).max_by_key(|t| t.chars().count()).unwrap_or(""));
                out.text = s(&all[now].1);
                out.choices = model(all.iter().map(|a| s(&a.1)).collect::<Vec<SharedString>>());
            }
            What::Number { value, unit, least, most, whole } => {
                out.kind = 2;
                out.slides = whole && unit == "%";
                (out.least, out.most, out.value) = (least as f32, most as f32, value.unwrap_or(least) as f32);
                out.text = s(&value.map(windowsill::core::home::number).unwrap_or_default());
                out.unit = s(&unit);
            }
            What::Time { value, .. } => (out.kind, out.text) = (3, s(&value)),
            What::Text { value, hint } => (out.kind, out.text, out.unit) = (4, s(&value), s(hint)),
            What::Days(d) => {
                out.kind = 5;
                chips = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"].iter().enumerate().map(|(i, n)| AutoChip { label: s(n), on: d.contains(&(i as u8)) }).collect();
            }
            What::Things => {
                out.kind = 6;
                chips = p.things(world, self.thing_search(p.no)).into_iter().map(|(t, on)| AutoChip { label: s(&t.name), on }).collect();
            }
        }
        out.chips = model(chips);
        out
    }

    fn thing_search(&self, no: u32) -> &str {
        let (of, text) = &self.auto.editor.things;
        if *of == no {
            text
        } else {
            ""
        }
    }

    // ---------------------------------------------------------------- what is done there

    pub(super) fn set_auto(&mut self, a: AutoAct) {
        if !matches!(a, AutoAct::Back) {
            self.auto.editor.leaving = false;
        }
        match a {
            AutoAct::New if self.settings.rules.len() < MOST_RULES => {
                let r = Rule { on: true, ..Default::default() };
                self.open_rule(r.clone(), r);
            }
            AutoAct::Edit(i) => {
                if let Some(r) = self.settings.rules.get(i).cloned() {
                    self.open_rule(r.clone(), r);
                }
            }
            AutoAct::On(i, on) => self.turn_rule(i, on),
            AutoAct::Board(on) => {
                self.settings.patch_bay = on;
                self.save();
            }
            AutoAct::Wide => {}
            AutoAct::Bay(a) => {
                if !self.set_bay(a) {
                    return;
                }
            }
            AutoAct::Search(t) if self.auto.editor.is_shut() => drop(self.set_bay(BayAct::Search(t))),
            AutoAct::Kind(i) if self.auto.editor.is_shut() => drop(self.set_bay(BayAct::Kind(i))),
            AutoAct::CloseAdd if self.auto.editor.is_shut() => drop(self.set_bay(BayAct::CloseAdd)),
            AutoAct::Join(j) if self.auto.editor.is_shut() => drop(self.set_bay(BayAct::Join(j))),
            a if a.part().is_some() && self.auto.editor.is_shut() => self.bay_edit(a),
            AutoAct::Menu(i, what) => self.rule_menu(i, what),
            AutoAct::NewGroup => {
                let name = self.free_name("New Group", None);
                self.settings.groups.push(Group { name, shut: false });
                self.auto.editor.naming = Some(self.settings.groups.len() - 1);
                self.save();
            }
            AutoAct::Shut(i) => {
                if let Some(g) = self.settings.groups.get_mut(i) {
                    g.shut = !g.shut;
                    self.save();
                }
            }
            AutoAct::NameGroup(i, name) => self.name_group(i, &name),
            AutoAct::GroupMenu(i, what) => self.group_menu(i, what),
            AutoAct::Undo => self.undo_gone(),
            AutoAct::Back => {
                let e = &mut self.auto.editor;
                if e.draft.as_ref().is_some_and(|d| *d != e.saved && !d.is_empty()) {
                    e.leaving = true;
                } else {
                    self.close_editor();
                }
            }
            AutoAct::Drop => self.close_editor(),
            AutoAct::Save => self.save_rule(),
            AutoAct::Try(by) => {
                if self.is_ready() {
                    let r = self.auto.editor.draft.clone().unwrap_or_default();
                    let by = if by == 0 { r.when.iter().find(|p| !p.off).map_or(0, |p| p.no) } else { by };
                    let preview = std::mem::take(&mut self.auto.editor.preview);
                    self.auto_try(&r, by, preview);
                }
            }
            AutoAct::Stop => self.auto_try_stop(),
            a => self.edit_rule(a),
        }
        self.refresh();
    }

    pub(super) fn gone(&mut self, text: String, what: Before) {
        self.auto.editor.gone = Some(Gone { text, until: sys::mono_ms() + UNDO_MS, what });
    }

    fn undo_gone(&mut self) {
        match self.auto.editor.gone.take().map(|g| g.what) {
            Some(Before::Draft(r)) => {
                if let Some(d) = &mut self.auto.editor.draft {
                    *d = *r;
                }
            }
            Some(Before::Board) => self.bay_undo(false),
            Some(Before::Rule(i, r)) => {
                self.settings.rules.insert(i.min(self.settings.rules.len()), *r);
                self.save();
            }
            Some(Before::Groups(groups, of)) => {
                self.settings.groups = groups;
                for (id, group) in of {
                    if let Some(r) = self.settings.rules.iter_mut().find(|r| r.id == id) {
                        r.group = group;
                    }
                }
                self.save();
            }
            None => {}
        }
    }

    fn rule_menu(&mut self, i: usize, what: i32) {
        let Some(r) = self.settings.rules.get(i).cloned() else { return };
        match what {
            0 => self.open_rule(r.clone(), r),
            1 if self.settings.rules.len() < MOST_RULES => {
                self.settings.last_rule += 1;
                let id = self.settings.last_rule;
                self.auto.last.remove(&id);
                self.settings.rules.insert(i + 1, Rule { id, name: format!("{} (Copy)", r.title()), ..r });
                self.save();
            }
            2 => self.remove_rule(i),
            10.. => {
                self.settings.rules[i].group = self.settings.groups.get(what as usize - 11).map(|g| g.name.clone()).unwrap_or_default();
                self.save();
            }
            _ => {}
        }
    }

    pub(super) fn turn_rule(&mut self, i: usize, on: bool) {
        if let Some(r) = self.settings.rules.get_mut(i) {
            r.on = on;
            let id = r.id;
            self.auto.results.remove(&id);
            self.auto_leave(id);
            self.save();
        }
    }

    pub(super) fn remove_rule(&mut self, i: usize) {
        let r = self.settings.rules.remove(i);
        self.auto_leave(r.id);
        self.auto_forget(r.id);
        self.gone(format!("\"{}\" was deleted.", r.title()), Before::Rule(i, Box::new(r)));
        self.save();
    }

    /// `name`, or with a number if another group has it.
    fn free_name(&self, name: &str, but: Option<usize>) -> String {
        let taken = |n: &str| n == "No Group" || self.settings.groups.iter().enumerate().any(|(i, g)| Some(i) != but && g.name == n);
        std::iter::once(name.to_string()).chain((2..).map(|n| format!("{name} {n}"))).find(|n| !taken(n)).unwrap_or_default()
    }

    fn name_group(&mut self, i: usize, name: &str) {
        // (the field says it a second time as it goes)
        if self.auto.editor.naming != Some(i) {
            return;
        }
        self.auto.editor.naming = None;
        let Some(old) = self.settings.groups.get(i).map(|g| g.name.clone()) else { return };
        let name: String = name.trim().chars().take(60).collect();
        if !name.is_empty() && name != old {
            let name = self.free_name(&name, Some(i));
            self.settings.rules.iter_mut().filter(|r| r.group == old).for_each(|r| r.group = name.clone());
            self.settings.groups[i].name = name;
        }
        self.save();
    }

    fn group_menu(&mut self, i: usize, what: i32) {
        if i >= self.settings.groups.len() {
            return;
        }
        match what {
            0 => self.auto.editor.naming = Some(i),
            1 if i > 0 => self.settings.groups.swap(i, i - 1),
            2 => {
                let before = Before::Groups(self.settings.groups.clone(), self.settings.rules.iter().map(|r| (r.id, r.group.clone())).collect());
                let g = self.settings.groups.remove(i);
                self.settings.rules.iter_mut().filter(|r| r.group == g.name).for_each(|r| r.group.clear());
                self.gone(format!("The group \"{}\" was deleted. Its automations stay.", g.name), before);
            }
            _ => {}
        }
        self.save();
    }

    pub(super) fn open_rule(&mut self, r: Rule, saved: Rule) {
        self.auto.results.remove(&TRY);
        self.auto.editor = Editor { draft: Some(r), saved, preview: std::mem::take(&mut self.auto.editor.preview), ..Default::default() };
    }

    fn close_editor(&mut self) {
        self.auto_try_stop();
        self.auto_forget(TRY);
        self.auto.editor = Editor { preview: std::mem::take(&mut self.auto.editor.preview), ..Default::default() };
        self.end_preview();
    }

    /// Whether nothing is missing. Else it says what, and shows where.
    fn is_ready(&mut self) -> bool {
        let e = &mut self.auto.editor;
        let Some(d) = &e.draft else { return false };
        let gap = d.gap();
        let at = match &mut e.wrong {
            Some(w) => {
                w.3 = true;
                Some(w.0)
            }
            None => gap.map(|g| g.0),
        };
        e.missing = gap.is_some();
        if let Some(no) = at.filter(|no| *no != 0) {
            e.open.extend(std::iter::once(no).chain(d.around(no)));
        }
        at.is_none()
    }

    fn save_rule(&mut self) {
        if !self.is_ready() {
            return;
        }
        let Some(mut r) = self.auto.editor.draft.clone() else { return };
        r.name = r.name.trim().to_string();
        if r.name.is_empty() {
            r.name = r.when[0].title(Section::When, &self.world()).chars().take(60).collect();
        }
        match self.settings.rules.iter().position(|o| o.id == r.id) {
            Some(i) => {
                self.auto_leave(r.id);
                self.settings.rules[i] = r.clone();
            }
            None => {
                r.id = self.settings.add_rule(r.clone());
                // (the number may have been that of one that is gone)
                self.auto.last.remove(&r.id);
            }
        }
        self.auto.results.remove(&r.id);
        self.save();
        self.close_editor();
    }

    fn edit_rule(&mut self, a: AutoAct) {
        let Some(mut d) = self.auto.editor.draft.take() else { return };
        let world = self.world().of(&d);
        let field = |d: &Rule, no: u32, field: usize| Some(d.part(no)?.fields(section_of(d, no)?, &world).into_iter().nth(field)?.what);
        let a = match a {
            AutoAct::Pick(no, f, label) => match field(&d, no, f) {
                Some(What::Choice { all, .. }) => AutoAct::Choose(no, f, all.iter().position(|a| a.1 == label).unwrap_or(0)),
                _ => AutoAct::Name(d.name.clone()),
            },
            a => a,
        };
        let search = match &a {
            AutoAct::Chip(no, ..) => self.thing_search(*no).to_string(),
            _ => String::new(),
        };
        let e = &mut self.auto.editor;
        if matches!(a, AutoAct::Choose(..) | AutoAct::PartMenu(..) | AutoAct::Option(..) | AutoAct::Kind(_)) {
            e.wrong = None;
        }
        match a {
            AutoAct::Name(n) => d.name = n.chars().take(80).collect(),
            AutoAct::Group(i) => d.group = if i == 0 { String::new() } else { self.settings.groups.get(i - 1).map(|g| g.name.clone()).unwrap_or_default() },
            AutoAct::IsOn(on) => d.on = on,
            AutoAct::Again(i) => d.again = Again::ALL[i.min(2)],
            AutoAct::Join(i) => d.join = Join::ALL[i.min(2)],
            AutoAct::Fold(no) => {
                if !e.open.remove(&no) {
                    e.open.insert(no);
                }
            }
            AutoAct::PartMenu(no, what) => match what {
                0 => {
                    if let Some(new) = d.copy(no) {
                        if e.open.contains(&no) {
                            e.open.insert(new);
                        }
                    }
                }
                1 => {
                    if let Some(p) = d.part_mut(no) {
                        p.off = !p.off;
                    }
                }
                2 | 3 => {
                    if let Some((place, i)) = d.place(no).filter(|p| what == 3 || p.1 > 0) {
                        d.shift(no, place, if what == 2 { i - 1 } else { i + 2 });
                    }
                }
                _ => {
                    let was = Box::new(d.clone());
                    d.remove(no);
                    self.gone("Deleted.".into(), Before::Draft(was));
                }
            },
            AutoAct::Add(place) => (e.adding, e.search) = (Some(place), String::new()),
            AutoAct::CloseAdd => e.adding = None,
            AutoAct::Search(text) => e.search = text,
            AutoAct::Kind(i) => {
                if let Some(place) = e.adding.take() {
                    let sec = place.slot.section();
                    if let Some(p) = new_part(sec, i, &world) {
                        match d.add(place, usize::MAX, p) {
                            Some(no) => drop(e.open.insert(no)),
                            None => e.wrong = Some((0, 0, "There is no room for more in this automation, or it is too deep inside of other blocks".into(), true)),
                        }
                    }
                }
            }
            AutoAct::Option(no, i) => {
                let was = Box::new(d.clone());
                if let Some(p) = d.part_mut(no) {
                    match usize::try_from(i) {
                        Ok(i) if i < p.options.len() => {
                            p.options.remove(i);
                            let what = if p.kind == "same" { "branch" } else { "option" };
                            self.gone(format!("The {what} was deleted."), Before::Draft(was));
                        }
                        Err(_) if p.options.len() < MOST_OPTIONS => p.options.push(Default::default()),
                        _ => {}
                    }
                }
            }
            AutoAct::Choose(no, f, to) => {
                let another = matches!(field(&d, no, f), Some(What::Choice { all, .. }) if all.get(to).is_some_and(|a| a.0 == ANOTHER));
                if another {
                    self.ask_program(no);
                }
                if let (Some(sec), Some(p)) = (section_of(&d, no), d.part_mut(no)) {
                    p.choose(sec, &world, f, to);
                }
            }
            AutoAct::Typed(no, f, text, left) => {
                if matches!(field(&d, no, f), Some(What::Things)) {
                    e.things = (no, text);
                } else if let (Some(sec), Some(p)) = (section_of(&d, no), d.part_mut(no)) {
                    let here = |w: &(u32, usize, String, bool)| (w.0, w.1) == (no, f);
                    match p.typed(sec, &world, f, &text) {
                        Ok(()) => {
                            if e.wrong.as_ref().is_some_and(here) {
                                e.wrong = None;
                            }
                            e.taken += left as i32;
                        }
                        Err(why) => {
                            let said = left || e.wrong.as_ref().is_some_and(|w| here(w) && w.3);
                            e.wrong = Some((no, f, why, said));
                        }
                    }
                }
            }
            AutoAct::Chip(no, f, i) => match (field(&d, no, f), d.part_mut(no)) {
                (Some(What::Things), Some(p)) => {
                    if let Some((t, _)) = p.things(&world, &search).into_iter().nth(i) {
                        p.thing(t);
                    }
                }
                (Some(What::Days(_)), Some(p)) => p.day(i as u8),
                _ => {}
            },
            AutoAct::Level(no, which, to) => {
                let data = match which {
                    0 => json!({ "brightness": to }),
                    1 => json!({ "contrast": to }),
                    2 => json!({ "gamma": to as f32 / 100.0 }),
                    _ => json!({ "vibrance": to }),
                };
                if let Some(p) = d.part_mut(no) {
                    p.levels = p.levels.unwrap_or_default().changed(&data).or(p.levels);
                    self.preview_picture(p);
                }
            }
            AutoAct::Normal(no) => {
                if let Some(p) = d.part_mut(no) {
                    p.levels = Some(Default::default());
                    self.preview_picture(p);
                }
            }
            AutoAct::Hold(no) => e.held = Some((no, None)),
            AutoAct::Over(i, lower) => {
                if let Some((no, _)) = e.held {
                    e.held = Some((no, target(&d, &e.lines, &e.open, no, i, lower)));
                }
            }
            AutoAct::LetGo => {
                if let Some((no, Some((_, _, place, at)))) = e.held.take() {
                    d.shift(no, place, at);
                }
            }
            AutoAct::Program(no, name) => {
                if let Some(p) = d.part_mut(no).filter(|p| p.kind == "program" && !name.is_empty()) {
                    (p.id, p.name) = (name.clone(), name);
                }
            }
            _ => {}
        }
        let e = &mut self.auto.editor;
        e.missing &= d.gap().is_some();
        e.draft = Some(d);
    }

    /// The same for a part of an automation that is not open in the editor. Returns how it is then.
    pub(super) fn edit_part(&mut self, r: Rule, no: u32, a: AutoAct) -> Option<Part> {
        self.auto.editor.draft = Some(r);
        self.edit_rule(a.of(no));
        self.auto.editor.draft.take()?.part(no).cloned()
    }

    /// Windows' dialog for a program that does not run now.
    fn ask_program(&self, no: u32) {
        let owner = self.settings_win.as_ref().and_then(|w| hwnd_of(w.window())).map_or(0, |h| h.0 as isize);
        std::thread::spawn(move || match setup::dialog(owner, None, w!("Programs"), w!("*.exe")) {
            Ok(file) => crate::app::ui_queue::post(crate::app::ui_queue::Cmd::Ui(UiAct::Auto(AutoAct::Program(no, programs::name(&file.to_string_lossy()))))),
            // (mostly: cancelled)
            Err(e) => log::info!("no program was chosen: {e}"),
        });
    }

    // ---------------------------------------------------------------- the picture while it is chosen

    fn preview_picture(&mut self, p: &Part) {
        let (Some(way), Some(levels)) = (p.way(), p.levels) else { return };
        let screens = self.facts.as_ref().map(|f| f.screens.as_slice()).unwrap_or_default();
        let before: Vec<Kept> = keep::changes(p, screens).iter().filter_map(|key| keep::read(key, self.facts.as_deref(), None)).collect();
        // (the first of each counts)
        for k in before {
            if !self.auto.editor.preview.iter().any(|o| o.key == k.key) {
                self.auto.editor.preview.push(k);
            }
        }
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
        let looking = self.bay_pictures() || e.draft.is_some() && self.settings_open() && self.settings_win.as_ref().is_some_and(|w| w.get_page() == PAGE_AUTO);
        if !looking {
            let kept = std::mem::take(&mut self.auto.editor.preview);
            self.auto_put_back(kept);
        }
    }

    /// Another setup was loaded: none of them runs any more.
    pub(super) fn leave_autos(&mut self) {
        let ids: Vec<u32> = self.settings.rules.iter().map(|r| r.id).collect();
        for id in ids {
            self.auto_leave(id);
            self.auto_forget(id);
        }
        self.close_editor();
        self.auto.runs.clear();
        self.save_runs();
        self.auto.results.clear();
    }
}

/// Where the part `no` would go if it was let go over the line `i`.
fn target(d: &Rule, lines: &[At], open: &HashSet<u32>, no: u32, i: usize, lower: bool) -> Option<Target> {
    let l = lines.get(i)?;
    // (into a list that is folded away nothing goes; below an open one is what is in it)
    let holds = l.kind == CARD && open.contains(&l.no) && d.part(l.no).is_some_and(|p| !p.slots().is_empty());
    let (mark, at) = match l.kind {
        CARD if lower && !holds => (2, l.index + 1),
        CARD => (1, l.index),
        ADD => (3, l.index),
        HEADING | TITLE => (2, 0),
        _ => return None,
    };
    d.can_move(no, l.place).then_some((i, mark, l.place, at))
}

/// The old one if it has the same in it: what is open or typed in stays so.
fn same_model<T: Clone + PartialEq + 'static>(old: ModelRc<T>, new: ModelRc<T>) -> ModelRc<T> {
    if old.iter().eq(new.iter()) {
        old
    } else {
        new
    }
}

pub(super) fn keep(old: &AutoLine, new: AutoLine) -> AutoLine {
    let kinds = |l: &AutoLine| l.fields.iter().map(|f| f.kind).collect::<Vec<_>>();
    let mut fields = new.fields.clone();
    if kinds(old) == kinds(&new) {
        for (i, n) in new.fields.iter().enumerate() {
            let Some(o) = old.fields.row_data(i) else { break };
            let n = AutoField { choices: same_model(o.choices.clone(), n.choices.clone()), chips: same_model(o.chips.clone(), n.chips.clone()), ..n };
            if n != o {
                old.fields.set_row_data(i, n);
            }
        }
        fields = old.fields.clone();
    }
    AutoLine { fields, frames: same_model(old.frames.clone(), new.frames.clone()), ..new }
}

/// Puts the new lines into the list, so that those that stay keep the mouse and the keyboard.
fn renew_lines(old: ModelRc<AutoLine>, new: Vec<AutoLine>, set: impl FnOnce(ModelRc<AutoLine>)) {
    let Some(m) = old.as_any().downcast_ref::<VecModel<AutoLine>>() else { return set(model(new)) };
    let key = |l: &AutoLine| (l.kind, l.no, l.of, l.slot);
    let was: Vec<_> = m.iter().map(|l| key(&l)).collect();
    let now: Vec<_> = new.iter().map(key).collect();
    let most = was.len().min(now.len());
    let front = (0..most).take_while(|i| was[*i] == now[*i]).count();
    let back = (0..most - front).take_while(|i| was[was.len() - 1 - i] == now[now.len() - 1 - i]).count();
    (front..was.len() - back).rev().for_each(|i| drop(m.remove(i)));
    for (i, l) in new.into_iter().enumerate() {
        if (front..now.len() - back).contains(&i) {
            m.insert(i, l);
        } else if let Some(o) = m.row_data(i) {
            let l = keep(&o, l);
            if l != o {
                m.set_row_data(i, l);
            }
        }
    }
}

/// "7:32 PM", or the day if it was not today.
pub(super) fn clock(at: i64) -> String {
    let t = last(Some(&at));
    t.strip_prefix("Today, ").map_or_else(|| t.replace(", ", "\n"), str::to_string)
}

/// "Dec 25, 7:32 PM"
pub(super) fn last(at: Option<&i64>) -> String {
    let when = at.and_then(|t| chrono::DateTime::from_timestamp(*t, 0)).map(|t| {
        let (t, now) = (t.with_timezone(&chrono::Local), chrono::Local::now());
        let clock = if sys::twelve_hours() { "%-I:%M %p" } else { "%H:%M" };
        let day = if t.date_naive() == now.date_naive() {
            "Today"
        } else if chrono::Datelike::year(&t) == chrono::Datelike::year(&now) {
            "%b %-d"
        } else {
            "%b %-d, %Y"
        };
        t.format(&format!("{day}, {clock}")).to_string()
    });
    when.unwrap_or("Never".into())
}
