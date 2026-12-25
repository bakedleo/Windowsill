//! Brightness, contrast, gamma and vibrance of the monitors, in two ways that the user chooses between: through
//! the functions of NVIDIA's driver that its Control Panel uses (app/nvidia.rs), and through Windows. Neither
//! ever stands in for the other.

use crate::app::{nvidia, sys};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Mutex, MutexGuard, OnceLock};
use windows::core::{w, PCWSTR};
use windows::Win32::Devices::Display::*;
use windows::Win32::Graphics::Gdi::{CreateDCW, DeleteDC, EnumDisplayDevicesW, DISPLAY_DEVICEW, HDC};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_BINARY};
use windows::Win32::UI::ColorSystem::{GetDeviceGammaRamp, SetDeviceGammaRamp};
use windowsill::core::pc::Screen;
use windowsill::core::picture::{alike, key, serial, straight, Levels, Ramp, Way};

struct Now {
    levels: Levels,
    /// The curve Windows had before.
    base: Box<Ramp>,
}

#[derive(Default)]
struct State {
    /// Changed through Windows, by monitor.
    windows: BTreeMap<String, Now>,
    /// What went wrong at the last change, by monitor.
    problems: BTreeMap<String, String>,
    /// The presets chosen last, by name.
    chosen: BTreeMap<(String, Way), String>,
    /// The monitors as last noted in the log.
    told: String,
    /// While trying things out: nothing is changed for real.
    dry: BTreeMap<(String, Way), Levels>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

/// What was set before the first change here. Kept on disk, for a way back also after a crash.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Before {
    nvidia: BTreeMap<String, nvidia::Before>,
    windows: BTreeMap<String, Vec<u16>>,
}

fn file() -> PathBuf {
    sys::data_dir().join("picture.json")
}

impl Before {
    fn load() -> Before {
        std::fs::read(file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    fn save(&self) -> Result<(), String> {
        let done = match self.nvidia.is_empty() && self.windows.is_empty() {
            true => match std::fs::remove_file(file()) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            },
            false => std::fs::write(file(), serde_json::to_vec(self).unwrap_or_default()),
        };
        done.map_err(|e| format!("The picture was not changed, because what was set before could not be noted: {e}"))
    }
}

fn dry() -> bool {
    std::env::var_os("WINDOWSILL_DRY").is_some()
}

struct Monitor {
    id: String,
    name: String,
    /// \\.\DISPLAY1
    device: String,
    hdr: bool,
    nvidia: bool,
}

/// Whether \\.\DISPLAY1 is on an NVIDIA card.
fn on_nvidia(device: &str) -> bool {
    for i in 0..64 {
        let mut d = DISPLAY_DEVICEW { cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
        if !unsafe { EnumDisplayDevicesW(PCWSTR::null(), i, &mut d, 0) }.as_bool() {
            break;
        }
        if text(&d.DeviceName) == device {
            return text(&d.DeviceID).to_uppercase().contains("VEN_10DE");
        }
    }
    false
}

/// What the monitor told Windows about itself.
fn edid(id: &str) -> Option<Vec<u8>> {
    let mut parts = id.split('#').skip(1);
    let path = format!(r"SYSTEM\CurrentControlSet\Enum\DISPLAY\{}\{}\Device Parameters", parts.next()?, parts.next()?);
    let path = sys::wide(&path);
    let mut data = vec![0u8; 1024];
    let mut size = data.len() as u32;
    unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, PCWSTR(path.as_ptr()), w!("EDID"), RRF_RT_REG_BINARY, None, Some(data.as_mut_ptr() as *mut _), Some(&mut size)) }.ok().ok()?;
    data.truncate(size as usize);
    Some(data)
}

fn text(t: &[u16]) -> String {
    String::from_utf16_lossy(&t[..t.iter().position(|c| *c == 0).unwrap_or(t.len())])
}

/// The monitors that show something.
fn monitors() -> Vec<Monitor> {
    if dry() {
        let one = |id: &str, name: &str| Monitor { id: id.into(), name: name.into(), device: String::new(), hdr: false, nvidia: id == "demo_left" };
        return vec![one("demo_left", "Left monitor"), one("demo_main", "Main monitor")];
    }
    let mut out: Vec<Monitor> = vec![];
    let mut places: Vec<(String, String)> = vec![];
    unsafe {
        let (mut paths, mut modes) = (0u32, 0u32);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut paths, &mut modes).is_err() {
            return out;
        }
        let mut path = vec![DISPLAYCONFIG_PATH_INFO::default(); paths as usize];
        let mut mode = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
        if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut paths, path.as_mut_ptr(), &mut modes, mode.as_mut_ptr(), None).is_err() {
            return out;
        }
        path.truncate(paths as usize);
        for p in path {
            let head = |t, size: usize, id| DISPLAYCONFIG_DEVICE_INFO_HEADER { r#type: t, size: size as u32, adapterId: p.sourceInfo.adapterId, id };
            let mut from = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
            from.header = head(DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, std::mem::size_of_val(&from), p.sourceInfo.id);
            let mut to = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
            to.header = head(DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, std::mem::size_of_val(&to), p.targetInfo.id);
            to.header.adapterId = p.targetInfo.adapterId;
            if DisplayConfigGetDeviceInfo(&mut from.header) != 0 {
                continue;
            }
            let device = text(&from.viewGdiDeviceName);
            let (path, mut name) = match DisplayConfigGetDeviceInfo(&mut to.header) {
                0 => (text(&to.monitorDevicePath), text(&to.monitorFriendlyDeviceName)),
                _ => Default::default(),
            };
            let id = key(&path, &device, edid(&path).and_then(|e| serial(&e)).as_deref());
            let mut color = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO::default();
            color.header = head(DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO, std::mem::size_of_val(&color), p.targetInfo.id);
            color.header.adapterId = p.targetInfo.adapterId;
            // (bit 1: it is switched on)
            let hdr = DisplayConfigGetDeviceInfo(&mut color.header) == 0 && color.Anonymous.value & 2 != 0;
            if name.is_empty() {
                name = "Monitor".into();
            }
            // (two that show the same are one here)
            if out.iter().any(|m| m.device == device) {
                continue;
            }
            places.push((id.clone(), key(&path, &device, None)));
            let nvidia = on_nvidia(&device);
            out.push(Monitor { id, name, device, hdr, nvidia });
        }
    }
    // (makers that give every monitor the same number)
    for (i, m) in out.iter_mut().enumerate() {
        if places.iter().filter(|p| p.0 == places[i].0).count() > 1 {
            m.id = places[i].1.clone();
        }
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    // two of the same model
    let names: Vec<String> = out.iter().map(|m| m.name.clone()).collect();
    for (i, m) in out.iter_mut().enumerate() {
        let same = names[..i].iter().filter(|n| **n == names[i]).count();
        if same > 0 {
            m.name = format!("{} {}", names[i], same + 1);
        }
    }
    out
}

struct Dc(HDC);

impl Dc {
    fn open(device: &str) -> Option<Dc> {
        let name = sys::wide(device);
        let dc = unsafe { CreateDCW(PCWSTR::null(), PCWSTR(name.as_ptr()), PCWSTR::null(), None) };
        (!dc.is_invalid()).then_some(Dc(dc))
    }

    fn curve(&self) -> Option<Box<Ramp>> {
        let mut r = Box::new([[0u16; 256]; 3]);
        unsafe { GetDeviceGammaRamp(self.0, r.as_mut_ptr() as *mut _) }.as_bool().then_some(r)
    }

    fn set(&self, r: &Ramp) -> bool {
        // (Windows may say yes and do nothing)
        unsafe { SetDeviceGammaRamp(self.0, r.as_ptr() as *const _) }.as_bool() && self.curve().is_some_and(|now| alike(&now, r))
    }
}

impl Drop for Dc {
    fn drop(&mut self) {
        let _ = unsafe { DeleteDC(self.0) };
    }
}

fn state() -> MutexGuard<'static, Option<State>> {
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if s.is_none() {
        *s = Some(State::default());
        // (the app ended without tidying up: Windows may still have its curve)
        if !dry() {
            let mut before = Before::load();
            if !before.windows.is_empty() {
                for m in monitors() {
                    if let (Some(base), Some(dc)) = (before.windows.get(&m.id).and_then(|b| ramp(b)), Dc::open(&m.device)) {
                        dc.set(&base);
                    }
                }
                before.windows.clear();
                let _ = before.save();
            }
        }
    }
    s
}

fn ramp(all: &[u16]) -> Option<Box<Ramp>> {
    if all.len() != 768 {
        return None;
    }
    let mut r = Box::new([[0u16; 256]; 3]);
    r.iter_mut().zip(all.chunks(256)).for_each(|(to, from)| to.copy_from_slice(from));
    Some(r)
}

const WRONG: &str = "This version of Windowsill does not understand it";

/// Where NVIDIA's driver has this monitor.
fn in_driver(m: &Monitor) -> Result<nvidia::Display, String> {
    match m.nvidia {
        true => nvidia::display(&m.device),
        false => Err(format!("{} is not connected to an NVIDIA card", m.name)),
    }
}

impl State {
    fn screen(&self, m: &Monitor, before: &Before) -> Screen {
        let mut out = Screen { id: m.id.clone(), name: m.name.clone(), ..Default::default() };
        out.chosen = [Way::Nvidia, Way::Windows].map(|way| self.chosen.get(&(m.id.clone(), way)).cloned());
        out.problem = self.problems.get(&m.id).cloned().unwrap_or_default();
        out.changed = before.nvidia.contains_key(&m.id) || self.windows.contains_key(&m.id) || self.dry.keys().any(|k| k.0 == m.id);
        if dry() {
            let now = |way| Some(self.dry.get(&(m.id.clone(), way)).copied().unwrap_or_default());
            out.windows = now(Way::Windows);
            out.nvidia = m.nvidia.then(|| now(Way::Nvidia)).flatten();
            out.followed = m.nvidia;
            return out;
        }
        if m.nvidia {
            match in_driver(m) {
                Ok(d) => (out.nvidia, out.followed) = (Some(d.levels()), d.followed()),
                Err(e) => out.problem = e,
            }
        }
        // (a monitor without such a curve, as over Remote Desktop, has nothing to set)
        if Dc::open(&m.device).is_some_and(|d| d.curve().is_some()) {
            out.windows = Some(self.windows.get(&m.id).map(|n| n.levels).unwrap_or_default());
        }
        out
    }

    fn set(&mut self, m: &Monitor, way: Way, data: &Value) -> Result<(), String> {
        let done = match way {
            Way::Windows if data.get("vibrance").is_some() => Err("Windows has no vibrance, only NVIDIA does".into()),
            Way::Nvidia if !m.nvidia => in_driver(m).map(|_| ()),
            _ if dry() => {
                let at = self.dry.entry((m.id.clone(), way)).or_default();
                *at = at.changed(data).ok_or(WRONG)?;
                log::info!("would set the picture of {} through {way:?}: {at:?}", m.name);
                Ok(())
            }
            Way::Nvidia => set_nvidia(m, data),
            Way::Windows => self.set_windows(m, data),
        };
        match &done {
            Ok(()) => self.problems.remove(&m.id),
            Err(e) => self.problems.insert(m.id.clone(), e.clone()),
        };
        done
    }

    fn set_windows(&mut self, m: &Monitor, data: &Value) -> Result<(), String> {
        if m.hdr {
            return Err(format!("{} is in HDR, where Windows does not change the picture", m.name));
        }
        let refused = || format!("Windows did not change the picture of {}", m.name);
        let dc = Dc::open(&m.device).ok_or_else(refused)?;
        let (was, base) = match self.windows.get(&m.id) {
            Some(n) => (n.levels, n.base.clone()),
            None => (Levels::default(), dc.curve().ok_or_else(refused)?),
        };
        let to = was.changed(data).ok_or(WRONG)?;
        let mut before = Before::load();
        before.windows.insert(m.id.clone(), base.iter().flatten().copied().collect());
        before.save()?;
        if !dc.set(&to.ramp(&base)) {
            dc.set(&was.ramp(&base));
            return Err(refused());
        }
        self.windows.insert(m.id.clone(), Now { levels: to, base });
        Ok(())
    }

    /// `way` None: both.
    fn back(&mut self, m: &Monitor, way: Option<Way>) -> Result<(), String> {
        self.problems.remove(&m.id);
        self.dry.retain(|k, _| k.0 != m.id || way.is_some_and(|w| w != k.1));
        if dry() {
            return Ok(());
        }
        let mut before = Before::load();
        if way != Some(Way::Nvidia) {
            if let Some(n) = self.windows.remove(&m.id) {
                if let Some(dc) = Dc::open(&m.device) {
                    dc.set(&n.base);
                }
                before.windows.remove(&m.id);
                before.save()?;
            }
        }
        if way != Some(Way::Windows) {
            if let Some(b) = before.nvidia.get(&m.id) {
                in_driver(m)?.restore(b).map_err(|e| format!("NVIDIA's driver did not take it: {e}"))?;
                before.nvidia.remove(&m.id);
                before.save()?;
            }
        }
        Ok(())
    }
}

fn set_nvidia(m: &Monitor, data: &Value) -> Result<(), String> {
    let d = in_driver(m)?;
    let to = d.levels().changed(data).ok_or(WRONG)?;
    let now = d.before();
    let mut before = Before::load();
    let first = !before.nvidia.contains_key(&m.id);
    if first {
        log::info!("the first change of {} through NVIDIA's driver; before: {now:?}, followed: {}", m.name, d.followed());
        before.nvidia.insert(m.id.clone(), now.clone());
        before.save()?;
    }
    d.set(to).map_err(|e| {
        // (half of it may have been done)
        let undone = d.restore(&now);
        log::warn!("NVIDIA's driver did not take {to:?} for {}: {e}; set back: {undone:?}", m.name);
        if first && undone.is_ok() {
            before.nvidia.remove(&m.id);
            let _ = before.save();
        }
        format!("NVIDIA's driver did not take it: {e}")
    })
}

/// The monitors and their pictures. Also sets a curve again that Windows has dropped, as it does when
/// monitors come and go.
pub fn look() -> Vec<Screen> {
    let mut s = state();
    let s = s.get_or_insert_with(State::default);
    let all = monitors();
    for m in &all {
        if let (Some(n), Some(dc)) = (s.windows.get(&m.id).filter(|_| !m.hdr), Dc::open(&m.device)) {
            let want = n.levels.ramp(&n.base);
            // (any other curve is somebody else's, who may keep it)
            if dc.curve().is_some_and(|now| !alike(&now, &want) && (alike(&now, &straight()) || alike(&now, &n.base))) {
                dc.set(&want);
            }
        }
    }
    let before = Before::load();
    let which = all.iter().map(|m| format!("{} ({}, nvidia {}, hdr {})", m.name, m.id, m.nvidia, m.hdr)).collect::<Vec<_>>().join("; ");
    if which != s.told {
        log::info!("monitors: {which}");
        s.told = which;
    }
    all.iter().map(|m| s.screen(m, &before)).filter(|s| s.nvidia.is_some() || s.windows.is_some() || !s.problem.is_empty()).collect()
}

fn each(monitor: Option<&str>, mut what: impl FnMut(&mut State, &Monitor) -> Result<(), String>) -> Result<(), String> {
    let mut s = state();
    let s = s.get_or_insert_with(State::default);
    let is = |m: &Monitor, name: &str| m.id == name || m.name.eq_ignore_ascii_case(name);
    let all: Vec<Monitor> = monitors().into_iter().filter(|m| monitor.is_none_or(|n| is(m, n))).collect();
    if all.is_empty() {
        return Err(match monitor {
            Some(name) => format!("No monitor called {name} is connected to this PC"),
            None => "No monitor is connected to this PC".into(),
        });
    }
    let mut done = false;
    let mut error = None;
    for m in &all {
        match what(s, m) {
            Ok(()) => done = true,
            Err(e) => error = Some(e),
        }
    }
    // (asked for all of them: one that cannot does not matter)
    match error {
        Some(e) if !done => Err(e),
        _ => Ok(()),
    }
}

/// `monitor` None: all of them.
pub fn set(monitor: Option<&str>, way: Way, data: &Value) -> Result<(), String> {
    each(monitor, |s, m| s.set(m, way, data))
}

/// The same, with what is saved under a name.
pub fn preset(monitor: Option<&str>, way: Way, name: &str, levels: Levels) -> Result<(), String> {
    each(monitor, |s, m| {
        s.set(m, way, &levels.values(way))?;
        s.chosen.insert((m.id.clone(), way), name.to_string());
        Ok(())
    })
}

/// Back to what was set before the first change here.
pub fn normal(monitor: Option<&str>, way: Option<Way>) -> Result<(), String> {
    each(monitor, |s, m| s.back(m, way))
}

/// Changes from Settings, one after the other. While a slider moves only its latest place counts.
pub fn later(monitor: String, way: Way, data: Value) {
    static LINE: OnceLock<Sender<((String, Way), Value)>> = OnceLock::new();
    let line = LINE.get_or_init(|| {
        let (tx, rx) = channel::<((String, Way), Value)>();
        std::thread::spawn(move || {
            while let Ok(first) = rx.recv() {
                let mut all = vec![first];
                while let Ok((m, d)) = rx.try_recv() {
                    match (all.iter_mut().find(|a| a.0 == m).map(|a| &mut a.1), &d) {
                        (Some(Value::Object(was)), Value::Object(new)) => was.extend(new.clone()),
                        _ => all.push((m, d)),
                    }
                }
                for ((m, way), d) in all {
                    if let Err(e) = set(Some(&m), way, &d) {
                        log::warn!("the picture was not changed: {e}");
                    }
                }
                crate::app::pc::look_now();
            }
        });
        tx
    });
    let _ = line.send(((monitor, way), data));
}

/// The app ends. What Windows was given goes; the driver keeps its settings, as those of its own Control Panel.
pub fn leave() {
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(s) = s.as_mut().filter(|s| !s.windows.is_empty()) {
        for m in monitors() {
            if s.windows.contains_key(&m.id) {
                let _ = s.back(&m, Some(Way::Windows));
            }
        }
    }
}
