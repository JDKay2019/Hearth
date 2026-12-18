//! What is in front on the screen: the top window that covers the middle of
//! the monitor, found by walking the windows from the top down.
//!
//! Only window properties are read (no messages are sent), so a game that is
//! busy loading can't hold us up; `WindowFromPoint` asks the window under the
//! point (WM_NCHITTEST), and a busy game answers late or not at all.
//!
//! Skipped on the way: hidden and minimized windows, windows Windows keeps out
//! of sight (other virtual desktops, suspended apps), click-through overlays
//! (ours, Steam's, AMD's: layered and transparent to the mouse) and windows
//! that don't cover the middle of the screen.

use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetTopWindow, GetWindow, GetWindowLongW, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible, GWL_EXSTYLE,
    GW_HWNDNEXT, WS_EX_LAYERED, WS_EX_TRANSPARENT,
};

/// One window on the way down, as `pick` needs it.
#[derive(Clone, Copy)]
pub struct Seen {
    pub visible: bool,
    pub iconic: bool,
    pub cloaked: bool,
    /// Layered and transparent to the mouse: an overlay drawn over others.
    pub click_through: bool,
    pub rect: RECT,
}

/// The first window that is really showing at `at`, from the top down.
pub fn pick(order: &[Seen], at: POINT) -> Option<usize> {
    order.iter().position(|w| {
        w.visible
            && !w.iconic
            && !w.cloaked
            && !w.click_through
            && w.rect.right - w.rect.left > 1
            && w.rect.bottom - w.rect.top > 1
            && (w.rect.left..w.rect.right).contains(&at.x)
            && (w.rect.top..w.rect.bottom).contains(&at.y)
    })
}

fn seen(h: HWND) -> Seen {
    unsafe {
        let mut rect: RECT = std::mem::zeroed();
        GetWindowRect(h, &mut rect);
        let visible = IsWindowVisible(h) != 0;
        let mut cloaked = 0u32;
        if visible {
            DwmGetWindowAttribute(h, DWMWA_CLOAKED as u32, &mut cloaked as *mut _ as *mut _, 4);
        }
        let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        Seen { visible, iconic: IsIconic(h) != 0, cloaked: cloaked != 0, click_through: ex & WS_EX_LAYERED != 0 && ex & WS_EX_TRANSPARENT != 0, rect }
    }
}

/// The monitor the user is looking at (the one with the focus), in pixels.
pub fn monitor() -> RECT {
    unsafe {
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY), &mut mi);
        mi.rcMonitor
    }
}

/// The window in front in the middle of `screen`, and its process id.
pub fn front(screen: RECT) -> Option<(usize, u32)> {
    let at = POINT { x: (screen.left + screen.right) / 2, y: (screen.top + screen.bottom) / 2 };
    unsafe {
        let mut h = GetTopWindow(std::ptr::null_mut());
        // A few thousand at most; the bound only guards against a loop in a changing list.
        for _ in 0..4096 {
            if h.is_null() {
                return None;
            }
            if pick(&[seen(h)], at).is_some() {
                let mut pid = 0;
                GetWindowThreadProcessId(h, &mut pid);
                return Some((h as usize, pid));
            }
            h = GetWindow(h, GW_HWNDNEXT);
        }
    }
    None
}

/// Is one of our own windows in front (the home screen, its in-game menu)?
pub fn ours_in_front() -> bool {
    front(monitor()).is_some_and(|(_, pid)| pid == std::process::id())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(l: i32, t: i32, r: i32, b: i32) -> Seen {
        Seen { visible: true, iconic: false, cloaked: false, click_through: false, rect: RECT { left: l, top: t, right: r, bottom: b } }
    }

    #[test]
    fn picks_the_window_really_showing() {
        let mid = POINT { x: 1920, y: 1080 };
        let game = w(0, 0, 3840, 2160);
        // Stats overlay / Steam overlay: click-through; hidden home screen; another desktop.
        let order = [
            Seen { click_through: true, ..w(0, 0, 3840, 2160) },
            Seen { visible: false, ..w(0, 0, 3840, 2160) },
            Seen { cloaked: true, ..w(0, 0, 3840, 2160) },
            Seen { iconic: true, ..w(0, 0, 3840, 2160) },
            w(3000, 0, 3840, 2160), // the in-game menu at the side
            w(1900, 1060, 1900, 1100), // empty
            game,
            w(0, 0, 3840, 2160), // the home screen behind the game
        ];
        assert_eq!(pick(&order, mid), Some(6));
        assert_eq!(pick(&order[7..], mid), Some(0));
        assert_eq!(pick(&order[..6], mid), None);
    }
}

#[cfg(test)]
mod live_check {
    /// Prints what is in front now (run by hand: --ignored --nocapture).
    #[test]
    #[ignore]
    fn print_front() {
        let r = super::monitor();
        println!("monitor {},{},{},{} front {:?}", r.left, r.top, r.right, r.bottom, super::front(r).map(|(w, p)| (format!("{w:#x}"), p)));
    }
}
