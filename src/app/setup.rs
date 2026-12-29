//! Settings > This PC: the setup to a file and back (core/setup.rs).

use crate::app::state::App;
use crate::app::theme;
use crate::app::ui::{hwnd_of, s};
use crate::app::ui_queue::{post, Cmd};
use crate::app::{shortcuts, sys};
use crate::SettingsWindow;
use slint::ComponentHandle;
use std::path::{Path, PathBuf};
use windows::core::{w, Interface, HSTRING, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{FileOpenDialog, FileSaveDialog, IFileDialog, IFileOpenDialog, IFileSaveDialog, SIGDN_FILESYSPATH};
use windowsill::core::settings::Settings;
use windowsill::core::setup;

/// As it was before a file was loaded.
fn before() -> PathBuf {
    sys::config_dir().join("settings.before.json")
}

impl App {
    pub(super) fn save_setup(&mut self, w: &SettingsWindow) {
        ask(w, true);
    }

    pub(super) fn load_setup(&mut self, w: &SettingsWindow) {
        ask(w, false);
    }

    /// A file was chosen.
    pub(super) fn setup_file(&mut self, save: bool, file: &Path) {
        let done = if save {
            std::fs::write(file, setup::write(&self.settings)).map(|_| "Saved.").map_err(|e| format!("The file cannot be written: {e}"))
        } else {
            self.read_setup(file).map(|_| "Loaded. Devices that Home Assistant does not share with this PC are left out until it does.")
        };
        match done {
            Ok(text) => self.setup_said(text, false, !save),
            Err(e) => {
                log::warn!("a setup file: {e}");
                self.setup_said(&e, true, false);
            }
        }
    }

    fn setup_said(&self, text: &str, bad: bool, undo: bool) {
        if let Some(w) = &self.settings_win {
            w.set_setup_note(s(text));
            w.set_setup_bad(bad);
            w.set_setup_undo(undo);
        }
    }

    fn read_setup(&mut self, file: &Path) -> Result<(), String> {
        // (not a whole disk image by mistake)
        let size = std::fs::metadata(file).map_err(|e| format!("The file cannot be read: {e}"))?.len();
        if size > 10_000_000 {
            return Err(setup::NOT_ONE.into());
        }
        let data = std::fs::read(file).map_err(|e| format!("The file cannot be read: {e}"))?;
        let new = setup::read(&data, &self.settings)?;
        if !sys::is_demo() {
            self.settings.save(&before()).map_err(|e| format!("The setup of now cannot be kept, so nothing was changed: {e}"))?;
        }
        self.previous = Some(Box::new(self.settings.clone()));
        self.take_setup(new);
        Ok(())
    }

    pub(super) fn undo_setup(&mut self, w: &SettingsWindow) {
        if let Some(old) = self.previous.take() {
            // (what is no part of the setup may have changed since)
            if let Ok(new) = setup::read(setup::write(&old).as_bytes(), &self.settings) {
                self.take_setup(new);
                self.setup_said("Everything is as it was before.", false, false);
            }
        }
        w.set_setup_undo(false);
    }

    fn take_setup(&mut self, new: Settings) {
        self.free_shortcuts();
        self.runs_now.clear();
        self.leave_autos();
        self.settings = new;
        (self.page, self.settings.popup_at) = (0, None);
        self.design = Default::default();
        self.editor = Default::default();
        self.beyond.clear();
        self.live = Default::default();
        crate::app::notes::close_where(|c| c.key.starts_with("live:"));
        self.set_shortcuts();
        self.save();
        theme::set_appearance(&self.settings.appearance);
        self.fill_appearance();
        self.restyle();
        shortcuts::sync(theme::icon());
        crate::app::notes::set(&self.settings.notes);
    }
}

/// Windows' own dialog, on a thread of its own: meanwhile the app goes on.
fn ask(w: &SettingsWindow, save: bool) {
    let owner = hwnd_of(w.window()).map_or(0, |h| h.0 as isize);
    let name = save.then(|| format!("Windowsill Settings {}.windowsill", chrono::Local::now().format("%Y-%m-%d")));
    std::thread::spawn(move || match dialog(owner, name, w!("Windowsill Settings"), w!("*.windowsill")) {
        Ok(file) => post(Cmd::SetupFile { save, file }),
        // (mostly: cancelled)
        Err(e) => log::info!("no setup file was chosen: {e}"),
    });
}

/// `save`: under this name. None: one that is there.
pub(super) fn dialog(owner: isize, save: Option<String>, what: PCWSTR, files: PCWSTR) -> windows::core::Result<PathBuf> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let d: IFileDialog = if save.is_some() {
            CoCreateInstance::<_, IFileSaveDialog>(&FileSaveDialog, None, CLSCTX_ALL)?.cast()?
        } else {
            CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_ALL)?.cast()?
        };
        d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: what, pszSpec: files }])?;
        if let Some(name) = save {
            d.SetDefaultExtension(w!("windowsill"))?;
            d.SetFileName(&HSTRING::from(name))?;
        }
        d.Show(HWND(owner as *mut _))?;
        let name = d.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = name.to_string().map(PathBuf::from);
        CoTaskMemFree(Some(name.0 as *const _));
        path.map_err(|_| windows::core::Error::empty())
    }
}
