//! What the app and the background service (src/service) both measure, and the right to shut down.

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Security::*;
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives};
use windows::Win32::System::Performance::*;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::{GetCurrentProcess, GetSystemTimes, OpenProcessToken};

pub fn boot() -> Option<String> {
    let up = chrono::Duration::milliseconds(unsafe { GetTickCount64() } as i64);
    let at = chrono::Utc::now() - up;
    // (to the minute: worked out anew after every start of the app, it should come out the same)
    use chrono::{DurationRound, SecondsFormat};
    Some(at.duration_round(chrono::Duration::minutes(1)).ok()?.to_rfc3339_opts(SecondsFormat::Secs, true))
}

pub fn memory() -> Option<u8> {
    let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { GlobalMemoryStatusEx(&mut m) }.ok()?;
    Some(m.dwMemoryLoad.min(100) as u8)
}

pub fn battery() -> (Option<u8>, Option<bool>) {
    let mut s = SYSTEM_POWER_STATUS::default();
    // (flags: 128 no battery, 255 unknown, 8 charging)
    if unsafe { GetSystemPowerStatus(&mut s) }.is_err() || s.BatteryFlag & 128 != 0 || s.BatteryLifePercent > 100 {
        return (None, None);
    }
    (Some(s.BatteryLifePercent), Some(s.BatteryFlag & 8 != 0))
}

/// Free space of the built-in drives. In whole GB, or it would change all the time.
pub fn disks() -> std::collections::BTreeMap<char, f64> {
    const FIXED: u32 = 3;
    let there = unsafe { GetLogicalDrives() };
    (0..26u32)
        .filter(|i| there >> i & 1 == 1)
        .filter_map(|i| {
            let letter = (b'A' + i as u8) as char;
            let root = HSTRING::from(format!("{letter}:\\"));
            let mut free = 0u64;
            unsafe {
                if GetDriveTypeW(&root) != FIXED {
                    return None;
                }
                GetDiskFreeSpaceExW(&root, None, None, Some(&mut free)).ok()?;
            }
            Some((letter, (free as f64 / 1e9).round()))
        })
        .collect()
}

pub struct Load {
    /// Idle and total time when last asked.
    cpu: Option<(u64, u64)>,
    /// The query and its counter.
    gpu: Option<(isize, isize)>,
}

impl Load {
    pub fn new() -> Load {
        let mut l = Load { cpu: None, gpu: None };
        l.cpu();
        let (mut q, mut c) = (0isize, 0isize);
        unsafe {
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut q) == 0 {
                if PdhAddEnglishCounterW(q, w!("\\GPU Engine(*)\\Utilization Percentage"), 0, &mut c) == 0 {
                    PdhCollectQueryData(q);
                    l.gpu = Some((q, c));
                } else {
                    PdhCloseQuery(q);
                }
            }
        }
        l
    }

    pub fn cpu(&mut self) -> Option<u8> {
        let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.ok()?;
        let n = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
        // (kernel time includes the idle time)
        let now = (n(idle), n(kernel) + n(user));
        let was = self.cpu.replace(now)?;
        let (idle, all) = (now.0.saturating_sub(was.0), now.1.saturating_sub(was.1));
        (all > 0).then(|| (100.0 * (1.0 - idle as f64 / all as f64)).round().clamp(0.0, 100.0) as u8)
    }

    /// The busiest part of the GPU, as Task Manager shows it: what all programs use of each part, added up.
    pub fn gpu(&mut self) -> Option<u8> {
        let (q, c) = self.gpu?;
        unsafe {
            if PdhCollectQueryData(q) != 0 {
                return None;
            }
            let (mut size, mut count) = (0u32, 0u32);
            PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE, &mut size, &mut count, None);
            if size == 0 {
                return None;
            }
            // (of u64: the items need that alignment)
            let mut buf = vec![0u64; size as usize / 8 + 1];
            let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
            if PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE, &mut size, &mut count, Some(items)) != 0 {
                return None;
            }
            let mut parts = std::collections::HashMap::<String, f64>::new();
            for i in std::slice::from_raw_parts(items, count as usize) {
                // pid_4711_luid_0x00000000_0x0000D3A5_phys_0_eng_0_engtype_3D
                let name = i.szName.to_string().unwrap_or_default();
                if let Some((_, part)) = name.split_once("_luid_").filter(|_| i.FmtValue.CStatus == 0) {
                    *parts.entry(part.to_string()).or_default() += i.FmtValue.Anonymous.doubleValue;
                }
            }
            parts.into_values().fold(None, |most: Option<f64>, v| Some(most.unwrap_or(0.0).max(v))).map(|v| v.round().clamp(0.0, 100.0) as u8)
        }
    }
}

/// Every user and the service have this right, but a program has to switch it on.
pub unsafe fn allow_shutdown() -> windows::core::Result<()> {
    let mut token = HANDLE::default();
    OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token)?;
    let mut p = TOKEN_PRIVILEGES { PrivilegeCount: 1, ..Default::default() };
    let r = LookupPrivilegeValueW(PCWSTR::null(), SE_SHUTDOWN_NAME, &mut p.Privileges[0].Luid).and_then(|_| {
        p.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
        AdjustTokenPrivileges(token, false, Some(&p), 0, None, None)?;
        // (it also says yes to an account without the right)
        match GetLastError() {
            ERROR_NOT_ALL_ASSIGNED => Err(ERROR_NOT_ALL_ASSIGNED.into()),
            _ => Ok(()),
        }
    });
    let _ = CloseHandle(token);
    r
}
