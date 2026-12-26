//! Where the service keeps what the app told it, and its log. Only the service and administrators can read there.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::*;
use windowsill::core::service::Config;

pub struct Store(PathBuf);

impl Store {
    pub fn new(folder: PathBuf) -> Store {
        Store(folder)
    }

    fn file(&self) -> PathBuf {
        self.0.join("config.bin")
    }

    pub fn load(&self) -> Option<Config> {
        let locked = std::fs::read(self.file()).ok()?;
        let r = seal(&locked, false).ok().and_then(|plain| serde_json::from_slice::<Config>(&plain).ok()).filter(Config::is_good);
        if r.is_none() {
            log::warn!("what the app told cannot be read");
        }
        r
    }

    pub fn save(&self, c: &Config) -> anyhow::Result<()> {
        let new = self.0.join("config.new");
        std::fs::write(&new, seal(&serde_json::to_vec(c)?, true)?)?;
        std::fs::rename(&new, self.file())?;
        Ok(())
    }

    pub fn forget(&self) {
        if let Err(e) = std::fs::remove_file(self.file()) {
            if e.kind() != std::io::ErrorKind::NotFound {
                log::warn!("cannot delete what the app told: {e}");
            }
        }
    }
}

/// Encrypts for this PC, or decrypts. (Not for an account: the one of the service has no password. Who may read the
/// file is what keeps others on this PC out.)
fn seal(data: &[u8], lock: bool) -> windows::core::Result<Vec<u8>> {
    unsafe {
        let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB::default();
        let how = CRYPTPROTECT_LOCAL_MACHINE | CRYPTPROTECT_UI_FORBIDDEN;
        if lock {
            CryptProtectData(&input, PCWSTR::null(), None, None, None, how, &mut out)?;
        } else {
            CryptUnprotectData(&input, None, None, None, None, how, &mut out)?;
        }
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        let _ = LocalFree(HLOCAL(out.pbData as _));
        Ok(v)
    }
}

struct FileLog(Mutex<std::fs::File>);

impl log::Log for FileLog {
    fn enabled(&self, m: &log::Metadata) -> bool {
        // (not what the libraries say: it may hold what goes over the line)
        m.target().to_ascii_lowercase().starts_with("windowsill")
    }
    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            if let Ok(mut f) = self.0.lock() {
                let _ = writeln!(f, "{} {:5} {}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"), r.level(), r.args());
            }
        }
    }
    fn flush(&self) {}
}

/// Starts the log over above 1 MB, and keeps one old one.
pub fn log_to(folder: &Path) {
    let path = folder.join("service.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 1_000_000) {
        let _ = std::fs::rename(&path, folder.join("service.old.log"));
    }
    if let Ok(f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = log::set_logger(Box::leak(Box::new(FileLog(Mutex::new(f)))));
        log::set_max_level(log::LevelFilter::Info);
    }
    std::panic::set_hook(Box::new(|info| log::error!("crash: {info}")));
}
