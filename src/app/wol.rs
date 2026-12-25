//! What Home Assistant needs to wake this PC through the network, and what would get in the way.

use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::System::Power::{DevicePowerEnumDevices, DEVICEPOWER_FILTER_DEVICES_PRESENT};
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;

const WIRED: u32 = 6;
const WIRELESS: u32 = 71;

pub struct Adapter {
    pub mac: String,
    name: String,
    wired: bool,
}

/// The network adapters in use: the wired ones, or without any the wireless ones.
pub fn adapters() -> Vec<Adapter> {
    let mut out = vec![];
    unsafe {
        let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if GetIfTable2(&mut table).is_err() || table.is_null() {
            return out;
        }
        for r in std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize) {
            // (bit 0: a real device, bit 1: a filter on top of one)
            let flags = r.InterfaceAndOperStatusFlags._bitfield;
            if flags & 1 == 0 || flags & 2 != 0 || r.OperStatus != IfOperStatusUp || r.PhysicalAddressLength != 6 || ![WIRED, WIRELESS].contains(&r.Type) {
                continue;
            }
            let mac = r.PhysicalAddress[..6].iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(":");
            let end = r.Description.iter().position(|c| *c == 0).unwrap_or(r.Description.len());
            out.push(Adapter { mac, name: String::from_utf16_lossy(&r.Description[..end]), wired: r.Type == WIRED });
        }
        FreeMibTable(table as *const _);
    }
    if out.iter().any(|a: &Adapter| a.wired) {
        out.retain(|a| a.wired);
    }
    out.sort_by(|a, b| a.mac.cmp(&b.mac));
    out.dedup_by(|a, b| a.mac == b.mac);
    out
}

/// The devices that may wake this PC, by name. None: Windows does not say.
fn wakers() -> Option<Vec<String>> {
    const WAKE_ENABLED: u32 = 0x0800_0000;
    let mut out = vec![];
    for i in 0..500 {
        let mut buf = [0u16; 512];
        let mut size = std::mem::size_of_val(&buf) as u32;
        let more = unsafe { DevicePowerEnumDevices(i, WAKE_ENABLED | DEVICEPOWER_FILTER_DEVICES_PRESENT, 0, Some(buf.as_mut_ptr() as *mut u8), &mut size) };
        if !more.as_bool() {
            break;
        }
        out.push(String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c == 0).unwrap_or(0)]));
    }
    (!out.is_empty()).then_some(out)
}

/// For Settings: whether it can work, and why not.
pub fn state() -> String {
    let all = adapters();
    let Some(a) = all.first() else {
        return "This PC has no network adapter that could wake it".into();
    };
    let mut out = vec![];
    if !a.wired {
        out.push("This PC is connected by Wi-Fi, where waking rarely works.".to_string());
    }
    if wakers().is_some_and(|w| !w.iter().any(|w| w.starts_with(&a.name) || a.name.starts_with(w.as_str()))) {
        out.push(format!("Windows does not let the network adapter wake this PC. In Device Manager, open {}, and turn on \"Allow this device to wake the computer\" under Power Management.", a.name));
    }
    const POWER: &str = r"SYSTEM\CurrentControlSet\Control\Session Manager\Power";
    if crate::app::sys::reg_dword(HKEY_LOCAL_MACHINE, POWER, "HiberbootEnabled") == Some(1) {
        out.push("Fast Startup is on in Windows. After a shutdown from the Start menu, many PCs then do not wake.".into());
    }
    if out.is_empty() {
        out.push("Nothing in Windows gets in the way. Waking also has to be on in the PC's own setup (BIOS), often called Wake on LAN.".into());
    }
    out.join(" ")
}
