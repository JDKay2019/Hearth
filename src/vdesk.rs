//! Virtual desktop swithing (prototype, off unless `virtual_desktop=1` in
//! `%LOCALAPPDATA%\Hearth\home.ini`, set from the home screen's settings).
//!
//! Console first: Game Mode lives on desktop 1, where sign-in lands (no slide
//! at start); "Switch to desktop" slides to another desktop (made if there is
//! none), and back again.
//!
//! Windows offers no supported way for an app to create or switch virtual
//! desktops (only the internal interfaces, which change between builds), so:
//! - which desktops exist, and which is current, is read from
//!   `HKCU\...\Explorer\VirtualDesktops` (`VirtualDesktopIDs`, `CurrentVirtualDesktop`);
//! - creating and switching use Windows' own shortcuts (Win+Ctrl+D, Win+Ctrl+Left/Right);
//! - our own windows are placed with the supported IVirtualDesktopManager.
//!
//! Every switch is checked; if it didn't land, the caller falls back to the
//! ordinary switching.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_BINARY};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, VK_CONTROL, VK_D, VK_LEFT, VK_LWIN, VK_RIGHT,
};

use crate::util;

const KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\VirtualDesktops";

/// The home screen's setting.
pub fn enabled() -> bool {
    std::fs::read_to_string(util::user_dir().join("home.ini"))
        .map(|t| t.lines().any(|l| l.trim().replace(' ', "") == "virtual_desktop=1"))
        .unwrap_or(false)
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn binary(name: &str) -> Option<Vec<u8>> {
    let (k, n) = (wide(KEY), wide(name));
    let mut len = 0u32;
    unsafe {
        if RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), RRF_RT_REG_BINARY, std::ptr::null_mut(), std::ptr::null_mut(), &mut len) != 0 {
            return None;
        }
        let mut buf = vec![0u8; len as usize];
        if RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), RRF_RT_REG_BINARY, std::ptr::null_mut(), buf.as_mut_ptr() as _, &mut len) != 0 {
            return None;
        }
        buf.truncate(len as usize);
        Some(buf)
    }
}

type Id = [u8; 16];

fn ids() -> Vec<Id> {
    binary("VirtualDesktopIDs").map(|b| b.chunks_exact(16).map(|c| c.try_into().unwrap()).collect()).unwrap_or_default()
}

fn current() -> Option<Id> {
    binary("CurrentVirtualDesktop").and_then(|b| b.get(..16).and_then(|c| c.try_into().ok()))
}

fn text(id: &Id) -> String {
    let g = guid(id);
    format!(
        "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        g.data1, g.data2, g.data3, g.data4[0], g.data4[1], g.data4[2], g.data4[3], g.data4[4], g.data4[5], g.data4[6], g.data4[7]
    )
}

fn guid(id: &Id) -> GUID {
    GUID {
        data1: u32::from_le_bytes([id[0], id[1], id[2], id[3]]),
        data2: u16::from_le_bytes([id[4], id[5]]),
        data3: u16::from_le_bytes([id[6], id[7]]),
        data4: id[8..16].try_into().unwrap(),
    }
}

/// Where the console desktop's id is kept (the home screen reads it too).
fn state_path() -> PathBuf {
    util::user_dir().join("console-desktop.txt")
}

/// The console desktop: always the first one ("console first": sign-in lands
/// there, so there is no slide at start). The Windows desktop is another one.
fn console() -> Option<Id> {
    let first = ids().into_iter().next().or_else(current)?;
    // The home screen keeps its window on the desktop named in this file.
    let t = text(&first);
    if std::fs::read_to_string(state_path()).map_or(true, |s| !s.trim().eq_ignore_ascii_case(&t)) {
        let _ = std::fs::write(state_path(), &t);
        crate::log!("vdesk: the console desktop is desktop 1 ({t})");
    }
    Some(first)
}

/// Win+Ctrl+`vk`, `times` times.
fn chord(vk: u16, times: usize) {
    let key = |vk: u16, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: (if up { KEYEVENTF_KEYUP } else { 0 }) | (if vk == VK_LEFT || vk == VK_RIGHT || vk == VK_LWIN { KEYEVENTF_EXTENDEDKEY } else { 0 }),
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    for i in 0..times {
        let v = [key(VK_LWIN, false), key(VK_CONTROL, false), key(vk, false), key(vk, true), key(VK_CONTROL, true), key(VK_LWIN, true)];
        let sent = unsafe { SendInput(v.len() as u32, v.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
        if sent as usize != v.len() {
            crate::log!("vdesk: Windows took {sent} of {} keys (error {})", v.len(), unsafe { windows_sys::Win32::Foundation::GetLastError() });
        }
        if i + 1 < times {
            std::thread::sleep(Duration::from_millis(120));
        }
    }
}

/// Wait until `ok(current desktop)` (up to 1.5 s).
fn wait(ok: impl Fn(Option<Id>) -> bool) -> bool {
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(1500) {
        if ok(current()) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    false
}

fn switch_to(target: Id) -> bool {
    let list = ids();
    let Some(cur) = current() else {
        crate::log!("vdesk: Windows doesn't report the current desktop");
        return false;
    };
    if cur == target {
        return true;
    }
    let (Some(a), Some(b)) = (list.iter().position(|i| *i == cur), list.iter().position(|i| *i == target)) else {
        return false;
    };
    chord(if b > a { VK_RIGHT } else { VK_LEFT }, a.abs_diff(b));
    let ok = wait(|c| c == Some(target));
    if ok {
        crate::log!("vdesk: switch {} -> {} ({} step(s)): ok", a + 1, b + 1, a.abs_diff(b));
    } else {
        // Windows drops synthetic keys while an administrator window is in
        // front (the installer, an elevated terminal), or before Explorer is ready.
        crate::log!("vdesk: switch {} -> {} ({} step(s)): did not land (in front: {})", a + 1, b + 1, a.abs_diff(b), foreground_name());
    }
    ok
}

/// Which desktop is shown and what is in front, for the log.
pub fn describe() -> String {
    let list = ids();
    let n = current().and_then(|c| list.iter().position(|i| *i == c)).map_or("?".into(), |i| (i + 1).to_string());
    format!("desktop {n} of {}, in front: {}", list.len(), foreground_name())
}

/// The program whose window is in front, for the log.
fn foreground_name() -> String {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid) };
    if pid == 0 {
        return "nothing".into();
    }
    crate::steam::process_name(pid).unwrap_or_else(|| format!("process {pid}"))
}

/// The desktop to go back to from Game Mode.
static RETURN_TO: std::sync::Mutex<Option<Id>> = std::sync::Mutex::new(None);

/// Slide to the console desktop (the first). True if we are there.
pub fn to_console() -> bool {
    let cur = current();
    let Some(c) = console() else {
        // Windows reports no desktops at all yet (early at sign-in, or only
        // one ever used): we are on the only one.
        return true;
    };
    if cur.is_some_and(|cur| cur != c) {
        if let Ok(mut r) = RETURN_TO.lock() {
            *r = cur;
        }
    }
    switch_to(c)
}

/// Slide to the Windows desktop: the one Game Mode was entered from, else the
/// first other one, else a new one (Win+Ctrl+D adds one at the end and goes there).
pub fn to_desktop() -> bool {
    let Some(c) = console() else { return false };
    let list = ids();
    let back = RETURN_TO.lock().ok().and_then(|r| *r).filter(|r| *r != c && list.contains(r)).or_else(|| list.iter().copied().find(|i| *i != c));
    if let Some(t) = back {
        // Once more if it didn't land (just after waking, say): the position is
        // read again, so a late first slide isn't followed by a second step.
        return switch_to(t) || switch_to(t);
    }
    chord(VK_D, 1);
    let ok = wait(|cur| cur.is_some_and(|cur| !list.contains(&cur)));
    crate::log!("vdesk: made a desktop for Windows (desktop {}): {}", ids().len(), if ok { "ok" } else { "did not land" });
    ok
}

// ----- our own windows (IVirtualDesktopManager, supported) -----

const CLSID_VDM: GUID = GUID { data1: 0xaa509086, data2: 0x5ca9, data3: 0x4c25, data4: [0x8f, 0x95, 0x58, 0x9d, 0x3c, 0x07, 0xb4, 0x8a] };
const IID_VDM: GUID = GUID { data1: 0xa5cd92ff, data2: 0x29be, data3: 0x454c, data4: [0x8d, 0x04, 0xd8, 0x28, 0x79, 0xfb, 0x3f, 0x1b] };

/// Put one of this process's windows (the cover screen) on the console desktop.
pub fn move_own_window(h: HWND) -> bool {
    use windows_sys::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_APARTMENTTHREADED};
    let Some(c) = console() else { return false };
    if h.is_null() {
        return false;
    }
    unsafe {
        let _ = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
        let mut o: *mut std::ffi::c_void = std::ptr::null_mut();
        if CoCreateInstance(&CLSID_VDM, std::ptr::null_mut(), CLSCTX_ALL, &IID_VDM, &mut o) != 0 || o.is_null() {
            return false;
        }
        let vt = *(o as *const *const usize);
        // 5 MoveWindowToDesktop(hwnd, REFGUID); 2 Release.
        let mv: unsafe extern "system" fn(*mut std::ffi::c_void, HWND, *const GUID) -> i32 = std::mem::transmute(*vt.add(5));
        let rel: unsafe extern "system" fn(*mut std::ffi::c_void) -> u32 = std::mem::transmute(*vt.add(2));
        let g = guid(&c);
        let r = mv(o, h, &g);
        rel(o);
        r == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guid_text_matches_windows() {
        // 5445b574-4d9c-4358-b36a-e1b21898d031 as stored in VirtualDesktopIDs.
        let id: Id = [0x74, 0xb5, 0x45, 0x54, 0x9c, 0x4d, 0x58, 0x43, 0xb3, 0x6a, 0xe1, 0xb2, 0x18, 0x98, 0xd0, 0x31];
        assert_eq!(text(&id), "5445b574-4d9c-4358-b36a-e1b21898d031");
    }
}

/// Game Mode isn't on its console desktop yet: it doesn't exist, or another
/// desktop is in front.
pub fn off_console() -> bool {
    match console() {
        // No desktops reported: the only one is the console.
        None => false,
        Some(c) => current().is_some_and(|cur| cur != c),
    }
}
