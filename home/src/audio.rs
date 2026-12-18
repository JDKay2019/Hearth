//! Sound output: volume, mute and the default output device (Core Audio).
//! Every call is short and made on the UI thread when a value changes or the
//! Audio page opens; nothing runs in the background.

use windows::core::{Interface, GUID, HRESULT, PCWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eCommunications, eConsole, eMultimedia, eRender, ERole, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
    DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_APARTMENTTHREADED, STGM_READ,
};

#[derive(Clone, Debug)]
pub struct Device {
    pub id: String,
    pub name: String,
}

fn init() {
    // Already initialised on the UI thread by winit (S_FALSE / changed mode): fine.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
}

fn enumerator() -> Option<IMMDeviceEnumerator> {
    init();
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok() }
}

fn pwstr_to_string(p: windows::core::PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe {
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

fn device_id(d: &IMMDevice) -> String {
    unsafe { d.GetId().map(pwstr_to_string).unwrap_or_default() }
}

fn device_name(d: &IMMDevice) -> String {
    unsafe {
        let Ok(store) = d.OpenPropertyStore(STGM_READ) else { return String::new() };
        let Ok(v) = store.GetValue(&PKEY_Device_FriendlyName) else { return String::new() };
        PropVariantToStringAlloc(&v).map(pwstr_to_string).unwrap_or_default()
    }
}

fn default_device() -> Option<IMMDevice> {
    unsafe { enumerator()?.GetDefaultAudioEndpoint(eRender, eConsole).ok() }
}

/// Active output devices, in Windows' order.
pub fn outputs() -> Vec<Device> {
    let Some(e) = enumerator() else { return Vec::new() };
    let mut v = Vec::new();
    unsafe {
        if let Ok(c) = e.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) {
            for i in 0..c.GetCount().unwrap_or(0) {
                if let Ok(d) = c.Item(i) {
                    v.push(Device { id: device_id(&d), name: device_name(&d) });
                }
            }
        }
    }
    v
}

pub fn default_output_id() -> Option<String> {
    default_device().map(|d| device_id(&d))
}

fn endpoint_volume() -> Option<IAudioEndpointVolume> {
    unsafe { default_device()?.Activate(CLSCTX_ALL, None).ok() }
}

/// (volume 0..1, muted) of the default output.
pub fn volume() -> Option<(f32, bool)> {
    let v = endpoint_volume()?;
    unsafe { Some((v.GetMasterVolumeLevelScalar().ok()?, v.GetMute().ok()?.as_bool())) }
}

pub fn set_volume(level: f32) -> bool {
    endpoint_volume().is_some_and(|v| unsafe { v.SetMasterVolumeLevelScalar(level.clamp(0.0, 1.0), std::ptr::null()).is_ok() })
}

pub fn set_mute(mute: bool) -> bool {
    endpoint_volume().is_some_and(|v| unsafe { v.SetMute(mute, std::ptr::null()).is_ok() })
}

// IPolicyConfig: the interface Windows' own Sound settings use to change the
// default device. Undocumented but stable since Windows 7 (EarTrumpet,
// SoundSwitch and others rely on it). SetDefaultEndpoint is vtable slot 13.
const CLSID_POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
const IID_POLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
type SetDefaultEndpointFn = unsafe extern "system" fn(*mut core::ffi::c_void, PCWSTR, ERole) -> HRESULT;

/// Make `id` the default output for every role (games, media and calls).
pub fn set_default_output(id: &str) -> bool {
    init();
    unsafe {
        let Ok(unk) = CoCreateInstance::<_, windows::core::IUnknown>(&CLSID_POLICY_CONFIG, None, CLSCTX_ALL) else {
            return false;
        };
        let mut raw: *mut core::ffi::c_void = std::ptr::null_mut();
        if unk.query(&IID_POLICY_CONFIG, &mut raw).is_err() || raw.is_null() {
            return false;
        }
        let vtbl = *(raw as *const *const usize);
        let set: SetDefaultEndpointFn = std::mem::transmute(*vtbl.add(13));
        let release: unsafe extern "system" fn(*mut core::ffi::c_void) -> u32 = std::mem::transmute(*vtbl.add(2));
        let wide: Vec<u16> = id.encode_utf16().chain(Some(0)).collect();
        let mut ok = true;
        for role in [eConsole, eMultimedia, eCommunications] {
            ok &= set(raw, PCWSTR(wide.as_ptr()), role).is_ok();
        }
        release(raw);
        ok
    }
}


// ----- spatial sound (Windows Sonic, Dolby Atmos, DTS) -----

/// Spatial sound formats, as Windows names them (SpatialAudioFormatSubtype),
/// with the names shown here. "" is Off.
pub const SPATIAL: &[(&str, &str)] = &[
    ("", "Off"),
    ("{B53D940C-B846-4831-9F76-D102B9B725A0}", "Windows Sonic"),
    ("{1459AC38-3875-49BF-BB59-0FE80F4D395D}", "Atmos Headphones"),
    ("{4C81E564-C8EF-4AD9-9F2C-9EF995533790}", "Atmos Speakers"),
    ("{A289735D-FA3E-4E35-9D7D-B6F896ACB2E7}", "Atmos Theatre"),
    ("{4444ACB0-8DC0-4C2C-A0D8-2C76DB470F86}", "DTS Headphone:X"),
    ("{ADAFD3C6-AC4C-404A-836A-9615E9060564}", "DTS:X Ultra"),
    ("{10201B4A-3322-4967-BF40-2CAA9BAFCA44}", "DTS:X Theatre"),
];

/// The default output's spatial sound: the formats it offers (indexes into
/// SPATIAL, Off first) and the one chosen.
#[derive(Clone, Debug)]
pub struct Spatial {
    pub choices: Vec<usize>,
    pub current: usize,
}

fn spatial_config() -> windows::core::Result<windows::Media::Audio::SpatialAudioDeviceConfiguration> {
    use windows::Media::Devices::{AudioDeviceRole, MediaDevice};
    let id = MediaDevice::GetDefaultAudioRenderId(AudioDeviceRole::Default)?;
    windows::Media::Audio::SpatialAudioDeviceConfiguration::GetForDeviceId(&id)
}

/// None: the output can't do spatial sound at all.
pub fn spatial() -> Option<Spatial> {
    let c = spatial_config().ok()?;
    if !c.IsSpatialAudioSupported().unwrap_or(false) {
        return None;
    }
    let chosen = c.DefaultSpatialAudioFormat().map(|h| h.to_string()).unwrap_or_default();
    let choices: Vec<usize> = (0..SPATIAL.len())
        .filter(|&i| i == 0 || c.IsSpatialAudioFormatSupported(&windows::core::HSTRING::from(SPATIAL[i].0)).unwrap_or(false))
        .collect();
    let current = SPATIAL.iter().position(|(g, _)| g.eq_ignore_ascii_case(&chosen)).filter(|i| choices.contains(i)).unwrap_or(0);
    Some(Spatial { choices, current })
}

/// Choose a spatial sound format for the default output ("" turns it off).
pub fn set_spatial(guid: &str) -> Result<(), String> {
    use windows::Media::Audio::SetDefaultSpatialAudioFormatStatus as S;
    let c = spatial_config().map_err(|e| e.to_string())?;
    let mut tries = vec![guid.to_string()];
    if guid.is_empty() {
        // Off: an empty format; some builds want the empty GUID instead.
        tries.push("{00000000-0000-0000-0000-000000000000}".into());
    }
    let mut last = String::from("Couldn't change spatial sound");
    for g in tries {
        let status = c.SetDefaultSpatialAudioFormatAsync(&windows::core::HSTRING::from(g.as_str())).and_then(|op| op.join()).and_then(|r| r.Status());
        crate::system::log(&format!("audio: spatial sound {g:?}: {status:?}"));
        match status {
            Ok(S::Succeeded) => return Ok(()),
            Ok(S::AccessDenied) => last = "Windows didn\u{2019}t allow the change".into(),
            Ok(S::LicenseExpired) | Ok(S::LicenseNotValidForAudioEndpoint) => last = "Needs its app\u{2019}s licence (Dolby Access or DTS)".into(),
            Ok(S::NotSupportedOnAudioEndpoint) => last = "Not available on this output".into(),
            _ => {}
        }
    }
    Err(last)
}
