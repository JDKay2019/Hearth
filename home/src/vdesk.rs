//! Virtual desktop switching (prototype): the session manager slides Game Mode
//! onto a desktop of its own (see the manager's vdesk.rs). Windows only lets a
//! program move its own windows between desktops, so the home screen keeps
//! itself on the console desktop.

use std::time::{Duration, Instant};

use windows::core::GUID;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::{IVirtualDesktopManager, VirtualDesktopManager};

use crate::{prefs, system};

pub struct Keeper {
    next: Instant,
    mgr: Option<IVirtualDesktopManager>,
}

impl Keeper {
    pub fn new() -> Keeper {
        Keeper { next: Instant::now(), mgr: None }
    }

    /// Four times a second while the setting is on: move our window to the console
    /// desktop if it isn't there (e.g. the setting was just turned on), and take
    /// the focus back if it was left on a window on another desktop: input would
    /// go there, and Windows would switch to that desktop.
    pub fn tick(&mut self) {
        if Instant::now() < self.next {
            return;
        }
        self.next = Instant::now() + Duration::from_millis(250);
        if !prefs::virtual_desktop() || system::TEST_MODE.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        let Some(id) = console_id() else { return };
        let Some(hwnd) = own_window() else { return };
        if self.mgr.is_none() {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                self.mgr = CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_ALL).ok();
            }
        }
        let Some(m) = &self.mgr else { return };
        unsafe {
            if m.GetWindowDesktopId(hwnd).is_ok_and(|d| d != id) {
                let r = m.MoveWindowToDesktop(hwnd, &id);
                system::log(&format!("vdesk: home screen moved to the console desktop: {r:?}"));
            }
            // Focus left behind on another desktop (e.g. a terminal at sign-in).
            let fg = windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow();
            let mut pid = 0u32;
            windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(fg, Some(&mut pid));
            if !fg.is_invalid() && pid != std::process::id() && m.IsWindowOnCurrentVirtualDesktop(fg).is_ok_and(|on| !on.as_bool()) && m.IsWindowOnCurrentVirtualDesktop(hwnd).is_ok_and(|on| on.as_bool()) {
                system::log("vdesk: the focus was on another desktop; taking it back");
                crate::shell::bring_to_front(hwnd.0 as usize);
            }
        }
    }
}

fn console_id() -> Option<GUID> {
    let dir = std::env::var_os("LOCALAPPDATA")?;
    let t = std::fs::read_to_string(std::path::PathBuf::from(dir).join("Hearth").join("console-desktop.txt")).ok()?;
    GUID::try_from(t.trim()).ok()
}

/// The home screen's main window.
pub fn own_window() -> Option<HWND> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId};
    let title: Vec<u16> = "Hearth Home\0".encode_utf16().collect();
    let h = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
    if h.is_null() {
        return None;
    }
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(h, &mut pid) };
    (pid == std::process::id()).then_some(HWND(h as _))
}

/// With Slide on: the console desktop exists and another desktop is in front
/// (Windows records the current one in the registry).
pub fn away_from_console() -> bool {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_BINARY};
    if !prefs::virtual_desktop() {
        return false;
    }
    let Some(console) = console_id() else { return false };
    let key: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\VirtualDesktops\0".encode_utf16().collect();
    let name: Vec<u16> = "CurrentVirtualDesktop\0".encode_utf16().collect();
    let mut buf = [0u8; 16];
    let mut len = 16u32;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_BINARY, std::ptr::null_mut(), buf.as_mut_ptr() as _, &mut len) };
    if r != 0 || len != 16 {
        return false;
    }
    let cur = GUID::from_values(
        u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]),
        u16::from_le_bytes([buf[4], buf[5]]),
        u16::from_le_bytes([buf[6], buf[7]]),
        buf[8..16].try_into().unwrap(),
    );
    cur != console
}
