//! The app's side of the background service (src/service): turning it on and off, telling it what is allowed on
//! this PC, and showing how it is doing.

use crate::app::scm::{self, Installed};
use crate::app::notes;
use crate::app::state::App;
use crate::app::sys;
use crate::app::ui::{hwnd_of, PAGE_THIS_PC};
use crate::app::ui_queue::{post, Cmd};
use anyhow::{ensure, Context, Result};
use slint::ComponentHandle;
use std::os::windows::io::FromRawHandle;
use windows::core::HSTRING;
use windows::Win32::Foundation::{ERROR_PIPE_BUSY, HANDLE};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Pipes::{GetNamedPipeServerProcessId, WaitNamedPipeW};
use windowsill::core::service::{explain, Answer, Config, Order, CONNECTING, DONE, EXE, LONGEST, PIPE, PIPE_RIGHTS, REFUSED, VERSION};

#[derive(Debug)]
pub enum Msg {
    /// What it was told (None: nothing, it was only asked), and what it said.
    Said(Option<Told>, Result<Answer, String>),
    /// It was to be turned on or off, and how that ended.
    Turned(bool, i32),
}

/// What the service is to know: with the key still encrypted for this account. None: this PC is not paired.
type Told = Option<Config>;

#[derive(Default)]
pub struct Background {
    installed: Option<Installed>,
    me: String,
    told: Option<Told>,
    answer: Option<Result<Answer, String>>,
    /// Windows is asking, or it is being talked to.
    turning: bool,
    talking: bool,
    /// Why turning it on or off did not work.
    note: String,
    look_at: u64,
    /// What an earlier version left beside the app was looked for.
    tidied: bool,
    ask_at: u64,
}

/// In place of the real service, for trying things out: one that was started with "try".
fn test_pipe() -> Option<String> {
    std::env::var("WINDOWSILL_SERVICE_PIPE").ok()
}

/// (a copy with folders of its own leaves the real one alone)
fn is_off() -> bool {
    sys::is_demo() || (!sys::copy_name().is_empty() && test_pipe().is_none())
}

fn bundled() -> std::path::PathBuf {
    sys::exe_dir().join(EXE)
}

/// An earlier version may have brought the service in a file of another name, always with its signature beside it.
/// (Not at once: an update that does not start well is taken back, and then needs them.)
fn tidy() {
    let ours = format!("{EXE}.minisig").to_lowercase();
    for signature in std::fs::read_dir(sys::exe_dir()).into_iter().flatten().flatten().map(|e| e.path()) {
        let name = signature.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        if name.starts_with("windowsill") && name.ends_with(".exe.minisig") && name != ours {
            let exe = signature.with_extension("");
            // (the signature last: without it the other would not be found again)
            let gone = match std::fs::remove_file(&exe) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => std::fs::remove_file(&signature),
            };
            log::info!("{} of an earlier version: {gone:?}", exe.display());
        }
    }
}

/// The user has heard of the service, and of the version that is in it. (The installer writes it too, where it has
/// asked, but no version.)
fn marker() -> std::path::PathBuf {
    sys::data_dir().join("service-told")
}

fn note_told() -> std::io::Result<()> {
    std::fs::write(marker(), VERSION.to_string())
}

const UPDATE: &str = "Update the Background Service";

impl App {
    pub(super) fn service_tick(&mut self, now: u64) {
        if is_off() {
            return;
        }
        let b = &mut self.background;
        if now >= b.look_at && !b.turning {
            b.look_at = now + 5_000;
            if b.me.is_empty() {
                b.me = scm::user().unwrap_or_default();
            }
            b.installed = match test_pipe() {
                Some(_) => Some(Installed { version: VERSION, owner: b.me.clone(), exe: bundled() }),
                None => scm::installed(),
            };
            if b.installed.is_none() {
                (b.told, b.answer) = (None, None);
            }
            if now >= self.started + 60_000 && !std::mem::replace(&mut self.background.tidied, true) {
                tidy();
                let icon = crate::app::theme::icon();
                std::thread::spawn(move || crate::app::shortcuts::update_uninstaller(icon));
            }
            self.tell_of_it(now);
            self.tell_of_update(now);
        }
        self.tell_service(now);
    }

    /// Once, to those who had Windowsill before there was a service.
    fn tell_of_it(&mut self, now: u64) {
        if now < self.started + 60_000 || !self.settings.paired() || test_pipe().is_some() || !bundled().exists() || marker().exists() {
            return;
        }
        // (when that cannot be noted, it would come again and again)
        if note_told().is_err() || self.background.installed.is_some() {
            return;
        }
        self.report("New: Background Service", "It keeps this PC in Home Assistant while nobody is signed in. You can turn it on under Settings > This PC.", "this-pc");
    }

    /// The one that is installed is older than the one that came with the app.
    fn service_is_old(&self) -> bool {
        let b = &self.background;
        bundled().exists() && b.installed.as_ref().is_some_and(|i| i.owner == b.me && i.version < VERSION)
    }

    /// Once for each version of the service. Settings says it until it is done.
    fn tell_of_update(&mut self, now: u64) {
        if now < self.started + 10_000 || !self.service_is_old() {
            return;
        }
        let told = std::fs::read_to_string(marker()).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(0);
        if told < VERSION && note_told().is_ok() {
            self.report(UPDATE, "This version of Windowsill brings a new one. Windows asks for your approval.", "service-update");
        }
    }

    /// From the notification. (With Settings open, Windows' question comes to the front, and what becomes of it is seen.)
    pub(super) fn update_service(&mut self) {
        self.open_settings(Some(PAGE_THIS_PC));
        if self.service_is_old() {
            self.turn_service(true);
        }
    }

    fn tell_service(&mut self, now: u64) {
        let b = &mut self.background;
        if b.talking || b.turning || b.installed.as_ref().is_none_or(|i| i.owner != b.me) {
            return;
        }
        let c = &self.settings.connection;
        let wanted = self.settings.paired().then(|| Config::new(c, c.key.clone(), &self.settings.pc));
        let lost = matches!(&b.answer, Some(Ok(a)) if a.set != wanted.is_some());
        let news = b.told.as_ref() != Some(&wanted);
        // (what is new at once, but one that does not answer only now and then)
        if now < b.ask_at && !(news && matches!(b.answer, None | Some(Ok(_)))) {
            return;
        }
        (b.ask_at, b.talking) = (now + 15_000, true);
        let what = (news || lost).then_some(wanted);
        std::thread::spawn(move || {
            let order = match &what {
                None => Ok(Order::Status),
                Some(None) => Ok(Order::Forget),
                Some(Some(c)) => sys::unprotect(&c.key).map(|key| Order::Set { config: Config { key, ..c.clone() } }),
            };
            let said = order.and_then(|o| talk(&o)).map_err(|e| format!("{e:#}"));
            post(Cmd::Service(Msg::Said(what, said)));
        });
    }

    pub(super) fn on_service(&mut self, m: Msg) {
        let b = &mut self.background;
        match m {
            Msg::Said(what, said) => {
                b.talking = false;
                match &said {
                    Ok(a) if a.ok => {
                        if what.is_some() {
                            b.told = what;
                        }
                    }
                    Ok(_) => log::warn!("the background service did not take that"),
                    Err(e) => {
                        if !matches!(&b.answer, Some(Err(old)) if old == e) {
                            log::info!("the background service: {e}");
                        }
                        b.told = None;
                    }
                }
                // (it is just connecting: look again soon)
                if matches!(&said, Ok(a) if a.set && !a.connected) {
                    b.ask_at = b.ask_at.min(sys::mono_ms() + 2_000);
                }
                b.answer = Some(said);
            }
            Msg::Turned(on, code) => {
                b.turning = false;
                (b.look_at, b.ask_at, b.told, b.answer) = (0, 0, None, None);
                b.note = match code {
                    DONE => String::new(),
                    REFUSED => format!("{}.", explain(code)),
                    _ => format!("Turning it {} did not work. {}.", if on { "on" } else { "off" }, explain(code)),
                };
                log::info!("the background service was to be turned {}: {code}", if on { "on" } else { "off" });
                let _ = note_told();
                if code == DONE {
                    notes::close_key(&format!("own:{UPDATE}"));
                }
                self.service_tick(sys::mono_ms());
            }
        }
        self.fill_service();
    }

    /// Also for a newer version of it.
    pub(super) fn turn_service(&mut self, on: bool) {
        let b = &mut self.background;
        if b.turning {
            return;
        }
        // (where the installed one is, nobody else can have changed it)
        let exe = if on { bundled() } else { b.installed.as_ref().map_or_else(bundled, |i| i.exe.clone()) };
        if is_off() || test_pipe().is_some() {
            b.note = "This is only a trial copy of Windowsill.".into();
            return self.fill_service();
        }
        (b.turning, b.note) = (true, String::new());
        let window = self.settings_win.as_ref().and_then(|w| hwnd_of(w.window())).map_or(0, |h| h.0 as isize);
        std::thread::spawn(move || {
            let r = std::process::Command::new(&exe).args([if on { "turn-on" } else { "turn-off" }, "--window", &window.to_string()]).status();
            let code = match r {
                Ok(s) => s.code().unwrap_or(1),
                Err(e) => {
                    log::warn!("{}: {e}", exe.display());
                    e.raw_os_error().unwrap_or(1)
                }
            };
            post(Cmd::Service(Msg::Turned(on, code)));
        });
        self.fill_service();
    }

    /// Settings > This PC, and what Settings > Updates has of it.
    pub(super) fn fill_service(&self) {
        let Some(w) = &self.settings_win else { return };
        let b = &self.background;
        let other = b.installed.as_ref().is_some_and(|i| i.owner != b.me);
        let text = match (&b.installed, &b.answer) {
            _ if b.turning => "Waiting for Windows".to_string(),
            _ if other => "Another Windows account on this PC has turned it on. It can be removed in Windows under Installed apps".into(),
            (None, _) => "Keeps this PC in Home Assistant while nobody is signed in: its load, disks and battery, and shutting it down. What you allow below also goes for it. Windows asks for your approval".into(),
            (_, None) => "On".into(),
            (_, Some(Err(_))) => "On, but it does not answer. Turn it off and on again if that stays".into(),
            (_, Some(Ok(a))) if a.connected => "On, and connected to Home Assistant. It takes over whenever Windowsill is not running".into(),
            (_, Some(Ok(a))) if a.state == CONNECTING => "On, and connecting to Home Assistant".into(),
            (_, Some(Ok(a))) => format!("On, but not connected. {}", a.state),
        };
        w.set_service_on(b.installed.is_some());
        w.set_service_can(!b.turning && !other && (b.installed.is_some() || bundled().exists()));
        w.set_service_text(text.as_str().into());
        w.set_service_note(b.note.as_str().into());
        w.set_service_update(self.service_is_old());
        w.set_service_update_text(match (b.turning, b.note.as_str()) {
            (true, _) => "Waiting for Windows".into(),
            (_, "") => "This version of Windowsill brings a new one. Windows asks for your approval. Until then the old one goes on working".into(),
            (_, note) => note.into(),
        });
    }
}

/// Tells the service, and returns its answer.
fn talk(order: &Order) -> Result<Answer> {
    let test = test_pipe();
    let name = HSTRING::from(test.as_deref().unwrap_or(PIPE));
    let open = || unsafe {
        // (whoever is at the other end may know who we are, but not act as us)
        CreateFileW(&name, PIPE_RIGHTS, FILE_SHARE_NONE, None, OPEN_EXISTING, SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION, None)
    };
    let pipe = match open() {
        Err(e) if e.code() == ERROR_PIPE_BUSY.to_hresult() => {
            unsafe { WaitNamedPipeW(&name, 3000) }.ok()?;
            open()
        }
        r => r,
    }
    .context("it does not run")?;
    let mut file = unsafe { std::fs::File::from_raw_handle(pipe.0) };
    // The key is only for the service, not for another program that took the name.
    if test.is_none() {
        let mut pid = 0u32;
        unsafe { GetNamedPipeServerProcessId(HANDLE(pipe.0), &mut pid)? };
        ensure!(scm::process() == Some(pid), "another program answers in its place");
    }
    use std::io::{BufRead, Read, Write};
    let mut line = serde_json::to_vec(order)?;
    line.push(b'\n');
    file.write_all(&line)?;
    let mut said = String::new();
    std::io::BufReader::new(file.take(LONGEST as u64)).read_line(&mut said)?;
    serde_json::from_str(&said).context("it says something odd")
}
