//! Keeps Windowsill's shortcuts (Start menu, desktop, pinned to the taskbar) and its entry in
//! Windows' list of apps on the icon the user picked. The exe's own icon cannot change.

use crate::app::sys;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use windows::core::{Interface, GUID, HSTRING, PCWSTR};
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;
use windowsill::core::icon::{ico_file, render_icon, IconStyle, ICO_SIZES};

static LATEST: AtomicU32 = AtomicU32::new(0);
static BUSY: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Points the shortcuts at the icon, on a thread of its own. Installed copy only: a portable
/// one has no shortcuts of ours. Runs at every start too, as the installer resets them.
pub fn sync(style: &'static IconStyle) {
    if !sys::is_installed_copy() {
        return;
    }
    // one at a time, and only the latest pick: picks can follow each other quickly
    let turn = LATEST.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || {
        let _one = BUSY.lock();
        if LATEST.load(Ordering::SeqCst) != turn {
            return;
        }
        match run(style) {
            Ok(0) => {}
            Ok(n) => log::info!("{n} shortcut(s) now show the {} icon", style.name),
            Err(e) => log::warn!("shortcut icons: {e:#}"),
        }
    });
}

fn run(style: &IconStyle) -> anyhow::Result<usize> {
    // a file per icon: Windows caches icons by path
    let dir = sys::data_dir().join("icons");
    std::fs::create_dir_all(&dir)?;
    let ico = dir.join(format!("{}.ico", style.id));
    let data = ico_bytes(style)?;
    if std::fs::read(&ico).ok().as_deref() != Some(&data[..]) {
        std::fs::write(&ico, &data)?;
    }
    let exe = std::env::current_exe()?;
    let mut changed = 0;
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        for lnk in candidates() {
            match point_at(&lnk, &exe, &ico, &dir) {
                Ok(true) => {
                    changed += 1;
                    refresh(&lnk);
                }
                Ok(false) => {}
                Err(e) => log::warn!("shortcut {}: {e}", lnk.display()),
            }
        }
        if changed > 0 {
            refresh_all();
        }
        CoUninitialize();
    }
    sys::set_installed_icon(&ico);
    Ok(changed)
}

/// Tells Windows that a file has a new icon.
pub fn refresh(p: &Path) {
    unsafe { SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW, Some(HSTRING::from(p).as_ptr() as *const _), None) }
}

/// Has Windows read the icons it shows again.
pub fn refresh_all() {
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) }
}

fn ico_bytes(style: &IconStyle) -> anyhow::Result<Vec<u8>> {
    let px: Vec<u8> = render_icon(style, 256, None).iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8]).collect();
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_raw(256, 256, px).expect("256 x 256 pixels").write_to(&mut png, image::ImageFormat::Png)?;
    Ok(ico_file(style, &ICO_SIZES, png.get_ref()))
}

/// Shortcuts that may be ours, by name.
fn candidates() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = [FOLDERID_Programs, FOLDERID_Desktop].iter().filter_map(known_folder).collect();
    if let Some(a) = known_folder(&FOLDERID_RoamingAppData) {
        dirs.push(a.join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar"));
    }
    let ours = |p: &PathBuf| p.file_name().map(|n| n.to_string_lossy().to_lowercase()).is_some_and(|n| n.contains("windowsill") && n.ends_with(".lnk"));
    dirs.iter().filter_map(|d| std::fs::read_dir(d).ok()).flat_map(|rd| rd.flatten().map(|e| e.path())).filter(ours).collect()
}

fn known_folder(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from)
    }
}

fn same(a: &str, b: &Path) -> bool {
    a.eq_ignore_ascii_case(&b.to_string_lossy())
}

/// Sets the icon of a shortcut to this exe. False when it is another program's, has the icon
/// already, or has one the user chose in Windows.
unsafe fn point_at(lnk: &Path, exe: &Path, ico: &Path, ours: &Path) -> windows::core::Result<bool> {
    let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
    let file: IPersistFile = link.cast()?;
    let path = HSTRING::from(lnk);
    file.Load(PCWSTR(path.as_ptr()), STGM_READWRITE)?;
    let text = |b: &[u16]| String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())]);
    let mut buf = [0u16; 1024];
    link.GetPath(&mut buf, std::ptr::null_mut(), 0)?;
    if !same(&text(&buf), exe) {
        return Ok(false);
    }
    let mut buf = [0u16; 1024];
    let mut index = 0;
    link.GetIconLocation(&mut buf, &mut index)?;
    let now = text(&buf);
    let from_us = now.is_empty() || same(&now, exe) || now.to_lowercase().starts_with(&ours.to_string_lossy().to_lowercase());
    if !from_us || same(&now, ico) {
        return Ok(false);
    }
    link.SetIconLocation(PCWSTR(HSTRING::from(ico).as_ptr()), 0)?;
    file.Save(PCWSTR(path.as_ptr()), true)?;
    Ok(true)
}

/// An update brings `uninstaller.bin` along, a setup program that copies nothing (installer/windowsill.iss). Run over
/// the installed copy, it teaches the uninstaller what this version has to remove. Takes a few seconds.
pub fn update_uninstaller(icon: &'static IconStyle) {
    let new = sys::exe_dir().join("uninstaller.bin");
    if !new.exists() || !sys::is_installed_copy() || sys::installed_uninstaller().is_none_or(|p| p.parent() != new.parent()) {
        return;
    }
    let dir = format!("/DIR={}", sys::exe_dir().display());
    let ran = std::process::Command::new(&new).args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/SP-", &dir]).status();
    match ran {
        Ok(s) if s.success() => {
            let gone = std::fs::remove_file(&new);
            log::info!("uninstaller updated: {gone:?}");
            // (it has written the installer's entry anew, with the icon of the installer)
            sync(icon);
        }
        // (the next start tries again)
        other => log::warn!("cannot update the uninstaller: {other:?}"),
    }
}
