//! Displays: the screens, projection (Win+P), the main display, and each
//! screen's resolution, refresh rate, HDR and scale.
//!
//! Mode changes are applied for this session only first (not saved), and the
//! UI asks "Keep these settings?" with a countdown. Only "Keep" saves them;
//! anything else (Revert, the countdown, a crash) goes back to the saved mode.

use std::ptr::{null, null_mut};

use windows_sys::Win32::Devices::Display::{
    DisplayConfigGetDeviceInfo, DisplayConfigSetDeviceInfo, GetDisplayConfigBufferSizes, QueryDisplayConfig, SetDisplayConfig,
    DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SOURCE_DEVICE_NAME,
    DISPLAYCONFIG_TARGET_DEVICE_NAME, QDC_ALL_PATHS, QDC_DATABASE_CURRENT, QDC_ONLY_ACTIVE_PATHS, SDC_APPLY, SDC_TOPOLOGY_CLONE,
    SDC_TOPOLOGY_EXTEND, SDC_TOPOLOGY_EXTERNAL, SDC_TOPOLOGY_INTERNAL,
};
use windows_sys::Win32::Foundation::LUID;
use windows_sys::Win32::Graphics::Gdi::{
    ChangeDisplaySettingsExW, EnumDisplaySettingsW, CDS_NORESET, CDS_SET_PRIMARY, CDS_UPDATEREGISTRY, DEVMODEW, DISP_CHANGE_SUCCESSFUL,
    DM_DISPLAYFREQUENCY, DM_INTERLACED, DM_PELSHEIGHT, DM_PELSWIDTH, DM_POSITION, ENUM_CURRENT_SETTINGS,
};

/// A screen's GDI name ("\\.\DISPLAY1"), null-terminated; "" means the main display.
fn wide(dev: &str) -> Option<Vec<u16>> {
    (!dev.is_empty()).then(|| dev.encode_utf16().chain(Some(0)).collect())
}

fn ptr(w: &Option<Vec<u16>>) -> *const u16 {
    w.as_ref().map_or(null(), |v| v.as_ptr())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Mode {
    pub w: u32,
    pub h: u32,
    pub hz: u32,
}

fn devmode() -> DEVMODEW {
    let mut dm: DEVMODEW = unsafe { std::mem::zeroed() };
    dm.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
    dm
}

pub fn current(dev: &str) -> Option<Mode> {
    let w = wide(dev);
    let mut dm = devmode();
    (unsafe { EnumDisplaySettingsW(ptr(&w), ENUM_CURRENT_SETTINGS, &mut dm) } != 0).then(|| Mode {
        w: dm.dmPelsWidth,
        h: dm.dmPelsHeight,
        hz: dm.dmDisplayFrequency,
    })
}

/// Every progressive 32-bit mode of a screen, largest first.
pub fn modes(dev: &str) -> Vec<Mode> {
    let w = wide(dev);
    let mut v = Vec::new();
    let mut i = 0;
    loop {
        let mut dm = devmode();
        if unsafe { EnumDisplaySettingsW(ptr(&w), i, &mut dm) } == 0 {
            break;
        }
        i += 1;
        let interlaced = unsafe { dm.Anonymous2.dmDisplayFlags } & DM_INTERLACED != 0;
        if dm.dmBitsPerPel == 32 && !interlaced && dm.dmDisplayFrequency > 1 {
            v.push(Mode { w: dm.dmPelsWidth, h: dm.dmPelsHeight, hz: dm.dmDisplayFrequency });
        }
    }
    v.sort_by(|a, b| b.cmp(a));
    v.dedup();
    v
}

/// Distinct resolutions, largest first.
pub fn resolutions(all: &[Mode]) -> Vec<(u32, u32)> {
    let mut r: Vec<(u32, u32)> = all.iter().map(|m| (m.w, m.h)).collect();
    r.sort_by(|a, b| (b.0 * b.1).cmp(&(a.0 * a.1)).then(b.0.cmp(&a.0)));
    r.dedup();
    r
}

/// Refresh rates available at a resolution, highest first.
pub fn rates(all: &[Mode], w: u32, h: u32) -> Vec<u32> {
    let mut r: Vec<u32> = all.iter().filter(|m| m.w == w && m.h == h).map(|m| m.hz).collect();
    r.sort_by(|a, b| b.cmp(a));
    r.dedup();
    r
}

fn change(dev: &str, m: Mode, save: bool) -> Result<(), i32> {
    let w = wide(dev);
    let mut dm = devmode();
    dm.dmPelsWidth = m.w;
    dm.dmPelsHeight = m.h;
    dm.dmDisplayFrequency = m.hz;
    dm.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY;
    let flags = if save { CDS_UPDATEREGISTRY } else { 0 };
    let r = unsafe { ChangeDisplaySettingsExW(ptr(&w), &dm, null_mut(), flags, null()) };
    if r == DISP_CHANGE_SUCCESSFUL {
        Ok(())
    } else {
        Err(r)
    }
}

/// Switch now, for this session only (not saved).
pub fn try_mode(dev: &str, m: Mode) -> Result<(), i32> {
    change(dev, m, false)
}

/// Save the mode as the display's setting.
pub fn keep_mode(dev: &str, m: Mode) -> Result<(), i32> {
    change(dev, m, true)
}

/// Back to the saved mode.
pub fn revert_mode(dev: &str) {
    let w = wide(dev);
    unsafe {
        ChangeDisplaySettingsExW(ptr(&w), null(), null_mut(), 0, null());
    }
}

// ----- HDR (same DisplayConfig calls as hearth.exe's hdr.rs) -----

const GET_ADVANCED_COLOR_INFO: u32 = 9;
const SET_ADVANCED_COLOR_STATE: u32 = 10;
const GET_ADVANCED_COLOR_INFO_2: u32 = 15; // Windows 11 24H2+
const SET_HDR_STATE: u32 = 16; // Windows 11 24H2+

#[repr(C)]
struct Header {
    ty: u32,
    size: u32,
    adapter: LUID,
    id: u32,
}

#[repr(C)]
struct GetInfo {
    h: Header,
    value: u32,
    color_encoding: u32,
    bits_per_channel: u32,
}

#[repr(C)]
struct GetInfo2 {
    h: Header,
    value: u32,
    color_encoding: u32,
    bits_per_channel: u32,
    active_color_mode: u32,
}

#[repr(C)]
struct SetState {
    h: Header,
    value: u32,
}

fn header(ty: u32, size: usize, adapter: LUID, id: u32) -> Header {
    Header { ty, size: size as u32, adapter, id }
}

/// The display paths (active ones, or every possible one) and, for
/// QDC_DATABASE_CURRENT, the projection Windows has saved.
fn query(flags: u32) -> (Vec<DISPLAYCONFIG_PATH_INFO>, Vec<DISPLAYCONFIG_MODE_INFO>, i32) {
    unsafe {
        for _ in 0..3 {
            let (mut np, mut nm) = (0u32, 0u32);
            if GetDisplayConfigBufferSizes(flags, &mut np, &mut nm) != 0 {
                break;
            }
            let mut paths: Vec<DISPLAYCONFIG_PATH_INFO> = vec![std::mem::zeroed(); np as usize];
            let mut modes: Vec<DISPLAYCONFIG_MODE_INFO> = vec![std::mem::zeroed(); nm as usize];
            let mut topo = 0i32;
            let topo_ptr = if flags == QDC_DATABASE_CURRENT { &mut topo as *mut i32 } else { null_mut() };
            let r = QueryDisplayConfig(flags, &mut np, paths.as_mut_ptr(), &mut nm, modes.as_mut_ptr(), topo_ptr);
            if r == 0 {
                paths.truncate(np as usize);
                modes.truncate(nm as usize);
                return (paths, modes, topo);
            }
            if r != 122 {
                break; // not ERROR_INSUFFICIENT_BUFFER (a display came or went: try again)
            }
        }
        (Vec::new(), Vec::new(), 0)
    }
}

fn targets() -> Vec<(LUID, u32)> {
    query(QDC_ONLY_ACTIVE_PATHS).0.iter().map(|p| (p.targetInfo.adapterId, p.targetInfo.id)).collect()
}

/// A screen that is on: its GDI name, monitor name(s) (two in Duplicate),
/// whether it's the main display, and the ids for DisplayConfig calls.
#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub device: String,
    pub name: String,
    pub primary: bool,
    /// Source adapter (LowPart, HighPart) and id: for scale.
    adapter: (u32, i32),
    source: u32,
    /// Targets (monitors) showing it: for HDR.
    targets: Vec<u32>,
}

impl Screen {
    fn luid(&self) -> LUID {
        LUID { LowPart: self.adapter.0, HighPart: self.adapter.1 }
    }
}

fn wtext(w: &[u16]) -> String {
    let n = w.iter().position(|&c| c == 0).unwrap_or(w.len());
    String::from_utf16_lossy(&w[..n])
}

/// The screens that are on, the main display first.
pub fn screens() -> Vec<Screen> {
    let mut out: Vec<Screen> = Vec::new();
    for p in query(QDC_ONLY_ACTIVE_PATHS).0 {
        let (a, sid, tid) = (p.sourceInfo.adapterId, p.sourceInfo.id, p.targetInfo.id);
        let mut src: DISPLAYCONFIG_SOURCE_DEVICE_NAME = unsafe { std::mem::zeroed() };
        src.header = DISPLAYCONFIG_DEVICE_INFO_HEADER { r#type: 1, size: std::mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32, adapterId: a, id: sid };
        if unsafe { DisplayConfigGetDeviceInfo(&mut src.header) } != 0 {
            continue;
        }
        let device = wtext(&src.viewGdiDeviceName);
        let mut tgt: DISPLAYCONFIG_TARGET_DEVICE_NAME = unsafe { std::mem::zeroed() };
        tgt.header = DISPLAYCONFIG_DEVICE_INFO_HEADER { r#type: 2, size: std::mem::size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32, adapterId: a, id: tid };
        let mut name = if unsafe { DisplayConfigGetDeviceInfo(&mut tgt.header) } == 0 { wtext(&tgt.monitorFriendlyDeviceName) } else { String::new() };
        if name.is_empty() {
            name = format!("Display {}", device.trim_start_matches("\\\\.\\DISPLAY"));
        }
        match out.iter_mut().find(|s| s.device == device) {
            Some(s) => {
                s.name = format!("{} + {name}", s.name);
                s.targets.push(tid);
            }
            None => {
                let w = wide(&device);
                let mut dm = devmode();
                let ok = unsafe { EnumDisplaySettingsW(ptr(&w), ENUM_CURRENT_SETTINGS, &mut dm) } != 0;
                let pos = unsafe { dm.Anonymous1.Anonymous2.dmPosition };
                out.push(Screen { device, name, primary: ok && pos.x == 0 && pos.y == 0, adapter: (a.LowPart, a.HighPart), source: sid, targets: vec![tid] });
            }
        }
    }
    out.sort_by_key(|s| !s.primary);
    out
}

/// Win+P: how Windows uses more than one screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Project {
    PcOnly,
    Duplicate,
    Extend,
    SecondOnly,
}

pub const PROJECTS: [Project; 4] = [Project::PcOnly, Project::Duplicate, Project::Extend, Project::SecondOnly];

impl Project {
    pub fn name(self) -> &'static str {
        match self {
            Project::PcOnly => "PC screen only",
            Project::Duplicate => "Duplicate",
            Project::Extend => "Extend",
            Project::SecondOnly => "Second screen only",
        }
    }
}

/// The current projection (None: Windows didn't say, or a custom layout).
pub fn project() -> Option<Project> {
    match query(QDC_DATABASE_CURRENT).2 {
        1 => Some(Project::PcOnly),
        2 => Some(Project::Duplicate),
        4 => Some(Project::Extend),
        8 => Some(Project::SecondOnly),
        _ => None,
    }
}

/// Screens plugged in (on or off).
pub fn connected() -> usize {
    let mut t: Vec<(u32, i32, u32)> = query(QDC_ALL_PATHS).0.iter().filter(|p| p.targetInfo.targetAvailable != 0).map(|p| (p.targetInfo.adapterId.LowPart, p.targetInfo.adapterId.HighPart, p.targetInfo.id)).collect();
    t.sort();
    t.dedup();
    t.len()
}

/// Switch projection, as Win+P does (Windows remembers each layout).
pub fn set_project(p: Project) -> Result<(), i32> {
    let topo = match p {
        Project::PcOnly => SDC_TOPOLOGY_INTERNAL,
        Project::Duplicate => SDC_TOPOLOGY_CLONE,
        Project::Extend => SDC_TOPOLOGY_EXTEND,
        Project::SecondOnly => SDC_TOPOLOGY_EXTERNAL,
    };
    match unsafe { SetDisplayConfig(0, null(), 0, null(), SDC_APPLY | topo) } {
        0 => Ok(()),
        e => Err(e),
    }
}

/// Make a screen the main display (others keep their place beside it).
pub fn set_primary(dev: &str) -> Result<(), i32> {
    let list = screens();
    let pos = |d: &str| {
        let w = wide(d);
        let mut dm = devmode();
        (unsafe { EnumDisplaySettingsW(ptr(&w), ENUM_CURRENT_SETTINGS, &mut dm) } != 0).then(|| unsafe { dm.Anonymous1.Anonymous2.dmPosition })
    };
    let origin = pos(dev).ok_or(-1)?;
    for s in &list {
        let Some(at) = pos(&s.device) else { continue };
        let w = wide(&s.device);
        let mut dm = devmode();
        dm.dmFields = DM_POSITION;
        dm.Anonymous1.Anonymous2.dmPosition.x = at.x - origin.x;
        dm.Anonymous1.Anonymous2.dmPosition.y = at.y - origin.y;
        let flags = CDS_UPDATEREGISTRY | CDS_NORESET | if s.device == dev { CDS_SET_PRIMARY } else { 0 };
        let r = unsafe { ChangeDisplaySettingsExW(ptr(&w), &dm, null_mut(), flags, null()) };
        if r != DISP_CHANGE_SUCCESSFUL {
            return Err(r);
        }
    }
    unsafe { ChangeDisplaySettingsExW(null(), null(), null_mut(), 0, null()) };
    Ok(())
}

// ----- scale (Windows' "Scale" in Display settings; DisplayConfig types -3 / -4) -----

const SCALES: [u32; 12] = [100, 125, 150, 175, 200, 225, 250, 300, 350, 400, 450, 500];

#[repr(C)]
struct DpiGet {
    h: Header,
    min: i32,
    cur: i32,
    max: i32,
}

#[repr(C)]
struct DpiSet {
    h: Header,
    scale: i32,
}

/// (current %, recommended %, the choices).
pub fn scale(s: &Screen) -> Option<(u32, u32, Vec<u32>)> {
    let mut g = DpiGet { h: header(-3i32 as u32, std::mem::size_of::<DpiGet>(), s.luid(), s.source), min: 0, cur: 0, max: 0 };
    if unsafe { DisplayConfigGetDeviceInfo(&mut g as *mut _ as *mut DISPLAYCONFIG_DEVICE_INFO_HEADER) } != 0 {
        return None;
    }
    let rec = g.min.unsigned_abs() as usize;
    let at = |rel: i32| SCALES.get((rec as i32 + rel).max(0) as usize).copied();
    let choices: Vec<u32> = (g.min..=g.max).filter_map(at).collect();
    Some((at(g.cur)?, *SCALES.get(rec)?, choices))
}

pub fn set_scale(s: &Screen, pct: u32) -> bool {
    let Some(rec) = scale(s).and_then(|(_, r, _)| SCALES.iter().position(|x| *x == r)) else { return false };
    let Some(want) = SCALES.iter().position(|x| *x == pct) else { return false };
    let v = DpiSet { h: header(-4i32 as u32, std::mem::size_of::<DpiSet>(), s.luid(), s.source), scale: want as i32 - rec as i32 };
    unsafe { DisplayConfigSetDeviceInfo(&v as *const _ as *const DISPLAYCONFIG_DEVICE_INFO_HEADER) == 0 }
}

/// (supported, enabled) for one display target, and whether the new API answered.
fn hdr_info(adapter: LUID, id: u32) -> Option<(bool, bool, bool)> {
    unsafe {
        let mut i2 = GetInfo2 {
            h: header(GET_ADVANCED_COLOR_INFO_2, std::mem::size_of::<GetInfo2>(), adapter, id),
            value: 0,
            color_encoding: 0,
            bits_per_channel: 0,
            active_color_mode: 0,
        };
        if DisplayConfigGetDeviceInfo(&mut i2 as *mut _ as *mut DISPLAYCONFIG_DEVICE_INFO_HEADER) == 0 {
            let supported = i2.value & (1 << 4) != 0 && i2.value & (1 << 3) == 0;
            return Some((supported, i2.value & (1 << 5) != 0, true));
        }
        let mut i = GetInfo {
            h: header(GET_ADVANCED_COLOR_INFO, std::mem::size_of::<GetInfo>(), adapter, id),
            value: 0,
            color_encoding: 0,
            bits_per_channel: 0,
        };
        if DisplayConfigGetDeviceInfo(&mut i as *mut _ as *mut DISPLAYCONFIG_DEVICE_INFO_HEADER) == 0 {
            let supported = i.value & 1 != 0 && i.value & 8 == 0;
            return Some((supported, i.value & 2 != 0, false));
        }
        None
    }
}

/// On an HDR screen, the brightness Windows gives SDR white (1.0 = 80 nits).
pub fn sdr_white(s: &Screen) -> Option<f32> {
    const GET_SDR_WHITE_LEVEL: u32 = 11;
    #[repr(C)]
    struct White {
        h: Header,
        level: u32,
    }
    let id = *s.targets.first()?;
    let mut w = White { h: header(GET_SDR_WHITE_LEVEL, std::mem::size_of::<White>(), s.luid(), id), level: 0 };
    let r = unsafe { DisplayConfigGetDeviceInfo(&mut w as *mut _ as *mut DISPLAYCONFIG_DEVICE_INFO_HEADER) };
    (r == 0 && w.level > 0).then(|| w.level as f32 / 1000.0)
}

/// None if the screen (every screen, for None) can't do HDR; otherwise whether it is on.
pub fn hdr(s: Option<&Screen>) -> Option<bool> {
    let mut any = None;
    for (a, id) in pick(s) {
        if let Some((true, on, _)) = hdr_info(a, id) {
            any = Some(any.unwrap_or(false) || on);
        }
    }
    any
}

/// Switch HDR on or off on a screen (every screen that supports it, for None).
pub fn set_hdr(s: Option<&Screen>, on: bool) -> bool {
    let mut ok = true;
    for (a, id) in pick(s) {
        let Some((true, _, new_api)) = hdr_info(a, id) else { continue };
        let ty = if new_api { SET_HDR_STATE } else { SET_ADVANCED_COLOR_STATE };
        let s = SetState { h: header(ty, std::mem::size_of::<SetState>(), a, id), value: on as u32 };
        ok &= unsafe { DisplayConfigSetDeviceInfo(&s as *const _ as *const DISPLAYCONFIG_DEVICE_INFO_HEADER) } == 0;
    }
    ok
}

fn pick(s: Option<&Screen>) -> Vec<(LUID, u32)> {
    match s {
        Some(s) => s.targets.iter().map(|t| (s.luid(), *t)).collect(),
        None => targets(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolutions_and_rates() {
        let all = vec![
            Mode { w: 1920, h: 1080, hz: 60 },
            Mode { w: 3840, h: 2160, hz: 60 },
            Mode { w: 1920, h: 1080, hz: 144 },
            Mode { w: 2560, h: 1440, hz: 120 },
        ];
        assert_eq!(resolutions(&all), vec![(3840, 2160), (2560, 1440), (1920, 1080)]);
        assert_eq!(rates(&all, 1920, 1080), vec![144, 60]);
    }
}
