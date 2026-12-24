//! What an update leaves for Windows to notice: changed icons, and a new uninstaller.

use crate::app::sys;
use std::path::Path;
use windows::core::HSTRING;
use windows::Win32::UI::Shell::*;

/// Tells Windows that a file has a new icon.
pub fn refresh(p: &Path) {
    unsafe { SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW, Some(HSTRING::from(p).as_ptr() as *const _), None) }
}

/// Has Windows read the icons it shows again.
pub fn refresh_all() {
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) }
}

/// An update brings the uninstaller along as `uninstaller.bin`: puts it in place of the one the
/// installer left, which the update itself does not touch.
pub fn update_uninstaller() {
    let new = sys::exe_dir().join("uninstaller.bin");
    if !new.exists() || !sys::is_installed_copy() {
        return;
    }
    let Some(old) = sys::installed_uninstaller().filter(|p| p.parent() == new.parent() && p.exists()) else { return };
    // a rename replaces the old file in one step; when that fails, the next start tries again
    match std::fs::rename(&new, &old) {
        Ok(()) => {
            refresh(&old);
            log::info!("uninstaller updated");
        }
        Err(e) => log::warn!("cannot update the uninstaller: {e}"),
    }
}
