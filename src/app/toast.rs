//! Windows' own notifications, with pictures, buttons and a field for a reply.
//!
//! Windows shows them under a name that is registered for this user, and hands back what is done with
//! them through a COM object, also hours later or after the app was started anew. All of it runs on a
//! thread of its own.

use crate::app::sys;
use crate::app::theme;
use crate::app::ui_queue::{post, Cmd};
use base64::Engine;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::OnceLock;
use windows::core::{implement, w, IUnknown, Interface, Result, GUID, HSTRING, PCWSTR};
use windows::Data::Xml::Dom::XmlDocument;
use windows::Win32::Foundation::{BOOL, CLASS_E_NOAGGREGATION, E_POINTER};
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::UI::Notifications::{INotificationActivationCallback, INotificationActivationCallback_Impl, NOTIFICATION_USER_INPUT_DATA};
use windows::UI::Notifications::{NotificationSetting, ToastNotification, ToastNotificationManager, ToastNotifier};
use windowsill::core::icon::render_icon;
use windowsill::core::notice::{name_of_tag, plain_xml, timer_xml, Notice, Used};

// (a test copy with its own folders must not take over what belongs to the real one)
const REAL: (&str, GUID) = ("Windowsill.App", GUID::from_u128(0x7c0e6f0b_53a4_4d0e_9a5e_2f6b1a7d94c3));
const TEST: (&str, GUID) = ("Windowsill.Test", GUID::from_u128(0x7c0e6f0b_53a4_4d0e_9a5e_2f6b1a7d94c4));
/// All of Home Assistant's are in one group.
const GROUP: PCWSTR = w!("home");
/// Pixels: Windows shows them about half as wide.
const PICTURE_WIDTH: u32 = 728;

fn me() -> (&'static str, GUID) {
    if std::env::var_os("WINDOWSILL_HOME").is_some() {
        TEST
    } else {
        REAL
    }
}

enum Job {
    Home { notice: Box<Notice>, seq: Option<i64> },
    Clear { tag: String, seq: i64 },
    ClearAll,
    Plain { title: String, text: String, launch: String },
    Ring { id: String, title: String, text: String, name: String },
}

static JOBS: OnceLock<Sender<Job>> = OnceLock::new();

fn send(j: Job) {
    // (a demo registers nothing with Windows)
    if sys::is_demo() {
        if let Job::Plain { title, text, .. } | Job::Ring { title, text, .. } = j {
            post(Cmd::Balloon { title, text });
        }
        return;
    }
    if let Some(s) = JOBS.get() {
        let _ = s.send(j);
    }
}

/// One of Home Assistant's. How it went comes as Cmd::PcDone, if `seq` says who waits for it.
pub fn show(notice: Notice, seq: Option<i64>) {
    send(Job::Home { notice: Box::new(notice), seq });
}

pub fn clear(tag: String, seq: i64) {
    send(Job::Clear { tag, seq });
}

pub fn clear_all() {
    send(Job::ClearAll);
}

/// One of the app itself; `launch` says what a click on it is (core::notice::Used).
pub fn plain(title: &str, text: &str, launch: &str) {
    send(Job::Plain { title: title.into(), text: text.into(), launch: launch.into() });
}

/// A timer is over.
pub fn ring(id: &str, title: &str, text: &str, name: &str) {
    send(Job::Ring { id: id.into(), title: title.into(), text: text.into(), name: name.into() });
}

/// Call once the event loop runs: Windows may hand something back at once.
pub fn start() {
    if sys::is_demo() {
        return;
    }
    let (tx, rx) = channel();
    if JOBS.set(tx).is_err() {
        return;
    }
    let icon = theme::icon();
    std::thread::Builder::new()
        .name("toasts".into())
        .spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            if let Err(e) = register(icon) {
                log::warn!("notifications cannot be registered: {e:#}");
            }
            let factory: IClassFactory = Factory.into();
            if let Err(e) = CoRegisterClassObject(&me().1, &factory, CLSCTX_LOCAL_SERVER, REGCLS_MULTIPLEUSE) {
                log::warn!("clicks on notifications will not arrive: {e}");
            }
            work(rx);
        })
        .expect("a thread");
}

/// Tells Windows the name and icon to show, and which program to start for a click.
fn register(icon: &windowsill::core::icon::IconStyle) -> anyhow::Result<()> {
    let (name, class) = me();
    let dir = sys::data_dir().join("icons");
    std::fs::create_dir_all(&dir)?;
    // (a file per icon: Windows remembers pictures by their path)
    let png = dir.join(format!("{}.png", icon.id));
    if !png.exists() {
        let px: Vec<u8> = render_icon(icon, 128, None).iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8]).collect();
        image::RgbaImage::from_raw(128, 128, px).expect("128 x 128 pixels").save(&png)?;
    }
    let class = format!("{{{class:?}}}");
    let app = format!(r"Software\Classes\AppUserModelId\{name}");
    let server = format!(r"Software\Classes\CLSID\{class}\LocalServer32");
    let title = if name == REAL.0 { "Windowsill" } else { "Windowsill (test)" };
    let exe = format!("\"{}\"", std::env::current_exe()?.display());
    for (path, value, text) in [(&server, "", exe.as_str()), (&app, "DisplayName", title), (&app, "IconUri", &png.to_string_lossy()), (&app, "CustomActivator", &class)] {
        if sys::reg_string(HKEY_CURRENT_USER, path, value).as_deref() != Some(text) {
            sys::reg_set(path, value, text)?;
        }
    }
    Ok(())
}

/// After another icon was picked.
pub fn sync_icon() {
    let icon = theme::icon();
    std::thread::spawn(move || {
        if let Err(e) = register(icon) {
            log::warn!("the icon of notifications: {e:#}");
        }
    });
}

fn pictures() -> PathBuf {
    sys::data_dir().join("notification-pictures")
}

fn work(jobs: Receiver<Job>) {
    tidy();
    // Windows 11 22H2
    let urgent = sys::windows_build() >= 22621;
    for j in jobs {
        match j {
            Job::Home { notice, seq } => {
                let picture = notice.picture.as_deref().and_then(|p| save_picture(&notice.id, p));
                let done = put(&notice.xml(picture.as_deref(), urgent), Some(&notice.name()));
                let error = done.err();
                if let Some(e) = &error {
                    log::warn!("a notification was not shown: {e}");
                }
                if seq.is_some() {
                    post(Cmd::PcDone { seq, error });
                }
            }
            Job::Clear { tag, seq } => {
                let app = HSTRING::from(me().0);
                let name = HSTRING::from(name_of_tag(&tag));
                // (there may be none any more, which is what was wanted)
                let _ = ToastNotificationManager::History().and_then(|h| h.RemoveGroupedTagWithId(&name, &group(), &app));
                post(Cmd::PcDone { seq: Some(seq), error: None });
            }
            Job::ClearAll => {
                let _ = ToastNotificationManager::History().and_then(|h| h.ClearWithId(&HSTRING::from(me().0)));
            }
            Job::Ring { id, title, text, name } => {
                if let Err(e) = put(&timer_xml(&title, &text, &name), Some(&name_of_tag(&id))) {
                    log::warn!("a timer rings without a Windows notification: {e}");
                    post(Cmd::Balloon { title, text });
                }
            }
            Job::Plain { title, text, launch } => {
                if let Err(e) = put(&plain_xml(&title, &text, &launch), None) {
                    log::info!("not shown as a Windows notification: {e}");
                    post(Cmd::Balloon { title, text });
                }
            }
        }
    }
}

fn group() -> HSTRING {
    unsafe { GROUP.to_hstring().unwrap_or_default() }
}

fn put(xml: &str, name: Option<&str>) -> std::result::Result<(), String> {
    let show = || -> Result<Option<NotificationSetting>> {
        let doc = XmlDocument::new()?;
        doc.LoadXml(&HSTRING::from(xml))?;
        let toast = ToastNotification::CreateToastNotification(&doc)?;
        if let Some(n) = name {
            toast.SetTag(&HSTRING::from(n))?;
            toast.SetGroup(&group())?;
        }
        let to: ToastNotifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(me().0))?;
        // (unknown until the first one was shown)
        if let Some(off) = to.Setting().ok().filter(|s| *s != NotificationSetting::Enabled) {
            return Ok(Some(off));
        }
        to.Show(&toast)?;
        Ok(None)
    };
    match show() {
        Ok(None) => Ok(()),
        Ok(Some(NotificationSetting::DisabledForApplication)) => Err("Notifications from Windowsill are turned off in the settings of Windows".into()),
        Ok(Some(_)) => Err("Notifications are turned off in the settings of Windows".into()),
        Err(e) => Err(format!("Windows did not show it: {}", e.message())),
    }
}

/// As a file, which is the only way Windows takes it. Drawn anew: Windows gets no file from outside.
fn save_picture(id: &str, base64: &str) -> Option<PathBuf> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(base64).ok()?;
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height, limits.max_alloc) = (Some(8000), Some(8000), Some(250_000_000));
    reader.limits(limits);
    let mut picture = match reader.decode() {
        Ok(p) => p,
        Err(e) => {
            log::warn!("the picture of a notification cannot be read: {e}");
            return None;
        }
    };
    if picture.width() > PICTURE_WIDTH {
        picture = picture.resize(PICTURE_WIDTH, PICTURE_WIDTH * 2, image::imageops::FilterType::Triangle);
    }
    let file = pictures().join(format!("{id}.jpg"));
    let saved = std::fs::create_dir_all(pictures()).and_then(|_| std::fs::File::create(&file));
    let mut out = saved.map_err(|e| log::warn!("the picture of a notification cannot be stored: {e}")).ok()?;
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88).encode_image(&picture.to_rgb8()).ok()?;
    Some(file)
}

/// Windows forgets a notification after three days; its picture goes then too.
fn tidy() {
    let old = |f: &std::fs::DirEntry| f.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|t| t.as_secs() > 4 * 86400);
    for f in std::fs::read_dir(pictures()).into_iter().flatten().flatten().filter(old) {
        let _ = std::fs::remove_file(f.path());
    }
}

// ---------------------------------------------------------------- what comes back

#[implement(IClassFactory)]
struct Factory;

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, outer: Option<&IUnknown>, iid: *const GUID, out: *mut *mut core::ffi::c_void) -> Result<()> {
        if out.is_null() || iid.is_null() {
            return Err(E_POINTER.into());
        }
        if outer.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let a: INotificationActivationCallback = Activator.into();
        unsafe { a.query(iid, out).ok() }
    }

    fn LockServer(&self, _: BOOL) -> Result<()> {
        Ok(())
    }
}

#[implement(INotificationActivationCallback)]
struct Activator;

impl INotificationActivationCallback_Impl for Activator_Impl {
    fn Activate(&self, _: &PCWSTR, arguments: &PCWSTR, inputs: *const NOTIFICATION_USER_INPUT_DATA, count: u32) -> Result<()> {
        let text = |p: &PCWSTR| if p.is_null() { String::new() } else { unsafe { p.to_string() }.unwrap_or_default() };
        let inputs = if inputs.is_null() { &[] } else { unsafe { std::slice::from_raw_parts(inputs, count as usize) } };
        let typed = inputs.iter().find(|i| text(&i.Key) == "reply").map(|i| text(&i.Value));
        post(Cmd::Toast { used: Used::read(&text(arguments)), typed: typed.unwrap_or_default() });
        Ok(())
    }
}
