//! The desktop color settings of NVIDIA's driver: what its Control Panel sets under "Adjust desktop color
//! settings". NVIDIA documents none of these functions. Every one is looked up in the driver first, and where
//! one is missing or answers with an error, nothing is changed and the user is told.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::ffi::{c_void, CString};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::{s, w, PCWSTR};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::System::Registry::*;
use windowsill::core::picture::{curve, Levels};

const STEPS: usize = 1024;

/// Red, green and blue of each step, 0 to 1.
#[repr(C)]
struct Curve {
    version: u32,
    steps: [[f32; 3]; STEPS],
    /// The driver takes only 1.
    one: u32,
}

#[repr(C)]
#[derive(Default)]
struct Vibrance {
    version: u32,
    now: i32,
    least: i32,
    most: i32,
    normal: i32,
}

fn version<T>() -> u32 {
    std::mem::size_of::<T>() as u32 | 1 << 16
}

type Named<T> = unsafe extern "C" fn(*const i8, *mut T) -> i32;

struct Driver {
    display_id: Named<u32>,
    handle: Named<*mut c_void>,
    set_curve: unsafe extern "C" fn(u32, *const Curve) -> i32,
    vibrance: unsafe extern "C" fn(*mut c_void, u32, *mut Vibrance) -> i32,
    set_vibrance: unsafe extern "C" fn(*mut c_void, u32, *const Vibrance) -> i32,
    place: unsafe extern "C" fn(u32, u32, *mut [u32; 4]) -> i32,
}

fn load() -> Result<Driver, String> {
    unsafe {
        let none = || "NVIDIA's driver is not installed, or not completely".to_string();
        let lib = LoadLibraryExW(w!("nvapi64.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).map_err(|_| none())?;
        let find: unsafe extern "C" fn(u32) -> *mut c_void = std::mem::transmute(GetProcAddress(lib, s!("nvapi_QueryInterface")).ok_or_else(none)?);
        let get = |id: u32| {
            let f = find(id);
            (!f.is_null()).then_some(f).ok_or_else(|| format!("This version of NVIDIA's driver does not have what Windowsill needs for it ({id:08x})"))
        };
            let start: unsafe extern "C" fn() -> i32 = std::mem::transmute(get(0x0150_E828)?);
            let r = start();
            if r != 0 {
                return Err(format!("NVIDIA's driver does not answer (error {r})"));
            }
            Ok(Driver {
                display_id: std::mem::transmute::<*mut c_void, Named<u32>>(get(0xAE45_7190)?),
                handle: std::mem::transmute::<*mut c_void, Named<*mut c_void>>(get(0x35C2_9134)?),
                set_curve: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(u32, *const Curve) -> i32>(get(0x7082_A053)?),
                vibrance: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, u32, *mut Vibrance) -> i32>(get(0x0E45_002D)?),
                set_vibrance: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, u32, *const Vibrance) -> i32>(get(0x4A82_C2B1)?),
                place: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(u32, u32, *mut [u32; 4]) -> i32>(get(0xD4A8_59F2)?),
            })
    }
}

fn driver() -> Result<&'static Driver, String> {
    static DRIVER: Mutex<Option<Result<&'static Driver, (Instant, String)>>> = Mutex::new(None);
    let mut d = DRIVER.lock().unwrap_or_else(|e| e.into_inner());
    // (right after signing in, or while a new driver is being installed, it may only be a matter of time)
    if !d.as_ref().is_some_and(|d| d.as_ref().is_ok() || d.as_ref().is_err_and(|e| e.0.elapsed() < Duration::from_secs(60))) {
        *d = Some(match load() {
            Ok(l) => Ok(Box::leak(Box::new(l))),
            Err(e) => {
                log::warn!("{e}");
                Err((Instant::now(), e))
            }
        });
    }
    match d.as_ref() {
        Some(Ok(d)) => Ok(d),
        Some(Err(e)) => Err(e.1.clone()),
        None => Err(String::new()),
    }
}

/// What was set before: as the driver counts, for red, green and blue each, and the vibrance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Before {
    /// Brightness three times, contrast three times, gamma three times.
    counts: [u32; 9],
    vibrance: i32,
}

pub struct Display {
    d: &'static Driver,
    id: u32,
    handle: *mut c_void,
    /// Where NVIDIA Control Panel keeps the settings of this monitor.
    kept: Option<String>,
}

/// A monitor that is connected to an NVIDIA card. `device`: \\.\DISPLAY1
pub fn display(device: &str) -> Result<Display, String> {
    let d = driver()?;
    let (mut id, mut handle) = (0u32, std::ptr::null_mut());
    let known = [device.replacen(r"\\.\", r"\\", 1), device.to_string()].iter().any(|name| {
        let Ok(name) = CString::new(name.as_str()) else { return false };
        unsafe { (d.display_id)(name.as_ptr().cast(), &mut id) == 0 && (d.handle)(name.as_ptr().cast(), &mut handle) == 0 }
    });
    if !known || id == 0 || handle.is_null() {
        return Err("NVIDIA's driver does not know this monitor".into());
    }
    let mut place = [0u32; 4];
    let kept = (unsafe { (d.place)(id, 1, &mut place) } == 0 && place[1] != 0)
        .then(|| format!(r"Software\NVIDIA Corporation\Global\NVTweak\Devices\{}-0", place[1] ^ 0xF000_0000))
        // (only where the Control Panel has made it: then this is the right place for certain)
        .filter(|k| Key::open(k, false).is_some())
        .map(|k| k + r"\Color");
    let out = Display { d, id, handle, kept };
    out.vibrance().ok_or("NVIDIA's driver does not tell the vibrance of this monitor")?;
    Ok(out)
}

/// What was applied here to monitors for which the Control Panel keeps nothing.
static APPLIED: Mutex<BTreeMap<u32, [u32; 9]>> = Mutex::new(BTreeMap::new());

/// What was asked for last. The driver counts in larger steps than percent: until something else changes it, this
/// is what is shown.
static ASKED: Mutex<BTreeMap<u32, (Levels, i32)>> = Mutex::new(BTreeMap::new());

const FIRST: u32 = 3_538_946;
const NORMAL: [u32; 9] = [100; 9];

impl Display {
    /// Whether a change made in NVIDIA Control Panel shows here.
    pub fn followed(&self) -> bool {
        self.kept.is_some()
    }

    fn vibrance(&self) -> Option<Vibrance> {
        let mut v = Vibrance { version: version::<Vibrance>(), ..Default::default() };
        let ok = unsafe { (self.d.vibrance)(self.handle, 0, &mut v) } == 0;
        (ok && v.least <= v.normal && v.normal < v.most && (v.least..=v.most).contains(&v.now)).then_some(v)
    }

    fn counts(&self) -> [u32; 9] {
        let Some(k) = self.kept.as_deref().and_then(|k| Key::open(k, false)) else {
            return APPLIED.lock().unwrap_or_else(|e| e.into_inner()).get(&self.id).copied().unwrap_or(NORMAL);
        };
        let mut all = NORMAL;
        for (i, v) in all.iter_mut().enumerate() {
            let range = if i < 6 { 80..=120 } else { 30..=280 };
            *v = k.number(&(FIRST + i as u32).to_string()).filter(|n| range.contains(n)).unwrap_or(100);
        }
        all
    }

    pub fn levels(&self) -> Levels {
        let c = self.counts();
        // (each color may have its own: then their middle)
        let mean = |i: usize| (c[i] + c[i + 1] + c[i + 2] + 1) / 3;
        let counts = [mean(0), mean(3), mean(6)];
        let raw = self.vibrance().map_or(0, |v| v.now);
        let asked = ASKED.lock().unwrap_or_else(|e| e.into_inner()).get(&self.id).copied();
        if let Some((l, _)) = asked.filter(|(l, v)| l.counts() == counts && *v == raw) {
            return l;
        }
        let v = self.vibrance().map_or(50, |v| {
            let part = |a: i32, b: i32| if b > 0 { a as f32 / b as f32 * 50.0 } else { 0.0 };
            let up = if v.now >= v.normal { part(v.now - v.normal, v.most - v.normal) } else { part(v.now - v.normal, v.normal - v.least) };
            (50.0 + up).round().clamp(0.0, 100.0) as u8
        });
        Levels::of_counts(counts, v).unwrap_or_default()
    }

    pub fn before(&self) -> Before {
        Before { counts: self.counts(), vibrance: self.vibrance().map_or(0, |v| v.now) }
    }

    pub fn set(&self, to: Levels) -> Result<(), String> {
        let was = self.levels();
        if to.counts() != was.counts() || to.vibrance == was.vibrance {
            let [b, c, g] = to.counts();
            self.apply([b, b, b, c, c, c, g, g, g])?;
        }
        if to.vibrance != was.vibrance {
            let v = self.vibrance().ok_or("it does not tell its vibrance")?;
            let part = (to.vibrance.min(100) as f32 - 50.0) / 50.0;
            let room = if part >= 0.0 { v.most - v.normal } else { v.normal - v.least };
            self.set_vibrance(v.normal + (part * room as f32).round() as i32)?;
        }
        let raw = self.vibrance().map_or(0, |v| v.now);
        ASKED.lock().unwrap_or_else(|e| e.into_inner()).insert(self.id, (to, raw));
        Ok(())
    }

    pub fn restore(&self, b: &Before) -> Result<(), String> {
        let good = b.counts.iter().enumerate().all(|(i, v)| if i < 6 { (80..=120).contains(v) } else { (30..=280).contains(v) });
        self.apply(if good { b.counts } else { NORMAL })?;
        self.set_vibrance(b.vibrance)
    }

    fn set_vibrance(&self, to: i32) -> Result<(), String> {
        let v = self.vibrance().ok_or("it does not tell its vibrance")?;
        let v = Vibrance { now: to.clamp(v.least, v.most), ..v };
        match unsafe { (self.d.set_vibrance)(self.handle, 0, &v) } {
            0 => Ok(()),
            e => Err(format!("error {e} for the vibrance")),
        }
    }

    fn apply(&self, all: [u32; 9]) -> Result<(), String> {
        let mut c = Box::new(Curve { version: version::<Curve>(), steps: [[0.0; 3]; STEPS], one: 1 });
        for (i, step) in c.steps.iter_mut().enumerate() {
            let x = i as f32 / (STEPS - 1) as f32;
            step.iter_mut().enumerate().for_each(|(n, v)| *v = curve([all[n], all[n + 3], all[n + 6]], x));
        }
        match unsafe { (self.d.set_curve)(self.id, &*c) } {
            0 => {}
            e => return Err(format!("error {e}")),
        }
        // For the sliders of the Control Panel, and for the driver, which sets it again after a restart.
        if let Some(k) = self.kept.as_deref().and_then(|k| Key::open(k, true)) {
            all.iter().enumerate().for_each(|(i, v)| k.put(&(FIRST + i as u32).to_string(), *v));
            k.put("NvCplGammaSet", 1);
        } else {
            APPLIED.lock().unwrap_or_else(|e| e.into_inner()).insert(self.id, all);
            log::warn!("NVIDIA Control Panel has no place for the settings of this monitor yet");
        }
        Ok(())
    }
}

struct Key(HKEY);

impl Key {
    fn open(path: &str, write: bool) -> Option<Key> {
        let path = crate::app::sys::wide(path);
        let mut k = HKEY::default();
        let r = unsafe {
            match write {
                true => RegCreateKeyExW(HKEY_CURRENT_USER, PCWSTR(path.as_ptr()), 0, None, REG_OPTION_NON_VOLATILE, KEY_READ | KEY_WRITE, None, &mut k, None),
                false => RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(path.as_ptr()), 0, KEY_READ, &mut k),
            }
        };
        r.is_ok().then_some(Key(k))
    }

    fn number(&self, name: &str) -> Option<u32> {
        let name = crate::app::sys::wide(name);
        let (mut v, mut size) = (0u32, 4u32);
        unsafe { RegGetValueW(self.0, None, PCWSTR(name.as_ptr()), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as *mut _), Some(&mut size)) }.is_ok().then_some(v)
    }

    fn put(&self, name: &str, v: u32) {
        let name = crate::app::sys::wide(name);
        let r = unsafe { RegSetValueExW(self.0, PCWSTR(name.as_ptr()), 0, REG_DWORD, Some(&v.to_le_bytes())) };
        if r.is_err() {
            log::warn!("NVIDIA Control Panel's settings cannot be written: {r:?}");
        }
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        let _ = unsafe { RegCloseKey(self.0) };
    }
}
