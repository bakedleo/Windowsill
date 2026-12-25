//! The sound devices that are plugged in, and which of them Windows uses.

use windows::core::{Interface, GUID, HRESULT, HSTRING, IUnknown, PCWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, STGM_READ};
use windowsill::core::pc::{Sound, SoundUse};

/// Id and name.
type Device = (String, String);

unsafe fn id_of(d: &IMMDevice) -> Option<String> {
    let p = d.GetId().ok()?;
    let id = p.to_string().ok();
    CoTaskMemFree(Some(p.0 as *const _));
    id
}

unsafe fn devices(all: &IMMDeviceEnumerator, flow: EDataFlow) -> Vec<Device> {
    let mut out: Vec<Device> = vec![];
    let Ok(list) = all.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) else { return out };
    for i in 0..list.GetCount().unwrap_or(0) {
        let Ok(d) = list.Item(i) else { continue };
        let name = d.OpenPropertyStore(STGM_READ).and_then(|s| s.GetValue(&PKEY_Device_FriendlyName)).map(|v| v.to_string()).unwrap_or_default();
        if let (Some(id), false) = (id_of(&d), name.is_empty()) {
            out.push((id, name));
        }
    }
    // (in an order that stays, and two of the same name can be told apart)
    out.sort();
    let names: Vec<String> = out.iter().map(|d| d.1.clone()).collect();
    for (i, d) in out.iter_mut().enumerate() {
        let same = names[..i].iter().filter(|n| **n == names[i]).count();
        if same > 0 {
            d.1 = format!("{} {}", names[i], same + 1);
        }
    }
    out
}

fn all() -> windows::core::Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

pub fn look() -> Option<Sound> {
    unsafe {
        let all = all().ok()?;
        let (outputs, inputs) = (devices(&all, eRender), devices(&all, eCapture));
        let used = |flow, role, of: &[Device]| {
            let id = id_of(&all.GetDefaultAudioEndpoint(flow, role).ok()?)?;
            of.iter().find(|d| d.0 == id).map(|d| d.1.clone())
        };
        let names = |of: &[Device]| of.iter().map(|d| d.1.clone()).collect();
        Some(Sound {
            output: used(eRender, eMultimedia, &outputs),
            output_calls: used(eRender, eCommunications, &outputs),
            input: used(eCapture, eMultimedia, &inputs),
            input_calls: used(eCapture, eCommunications, &inputs),
            outputs: names(&outputs),
            inputs: names(&inputs),
        })
    }
}

/// What Windows' own sound settings use to choose a device. There is no official way for programs.
const POLICY: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
const POLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
const SET_DEFAULT: usize = 13;

pub fn choose(which: SoundUse, name: &str) -> Result<(), String> {
    let (flow, roles): (_, &[ERole]) = match which {
        SoundUse::Output => (eRender, &[eConsole, eMultimedia]),
        SoundUse::OutputCalls => (eRender, &[eCommunications]),
        SoundUse::Input => (eCapture, &[eConsole, eMultimedia]),
        SoundUse::InputCalls => (eCapture, &[eCommunications]),
    };
    unsafe {
        let found = all().ok().and_then(|a| devices(&a, flow).into_iter().find(|d| d.1.eq_ignore_ascii_case(name)));
        let id = HSTRING::from(found.ok_or_else(|| format!("{name} is not plugged in to this PC"))?.0);
        let set = || -> windows::core::Result<()> {
            let object: IUnknown = CoCreateInstance(&POLICY, None, CLSCTX_ALL)?;
            let mut config = std::ptr::null_mut();
            object.query(&POLICY_CONFIG, &mut config).ok()?;
            // (released with this)
            let config = IUnknown::from_raw(config);
            let table = *(config.as_raw() as *const *const usize);
            let f: unsafe extern "system" fn(*mut std::ffi::c_void, PCWSTR, ERole) -> HRESULT = std::mem::transmute(*table.add(SET_DEFAULT));
            roles.iter().try_for_each(|r| f(config.as_raw(), PCWSTR(id.as_ptr()), *r).ok())
        };
        set().map_err(|e| format!("Windows did not do it: {}", e.message()))
    }
}
