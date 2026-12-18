//! Taskbar hide/show, the AppBar auto-hide fallback, and the persisted state
//! that lets `--restore` (or the next launch) recover after a hard kill.

use std::collections::VecDeque;
use std::fs;
use std::path::PathBuf;
use std::ptr::null;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
use windows_sys::Win32::UI::Shell::{
    SHAppBarMessage, ABM_GETSTATE, ABM_SETSTATE, ABS_ALWAYSONTOP, ABS_AUTOHIDE, APPBARDATA,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowW, GetClassNameW, ShowWindow, SW_HIDE, SW_SHOWNA,
};

use crate::util::{self, from_wide, wide};

/// Persisted in `%LOCALAPPDATA%\Hearth\state.json`.
#[derive(Serialize, Deserialize, Default, Clone, Debug)]
pub struct PersistedState {
    pub taskbar_hidden: bool,
    /// Some(previous) if the AppBar fallback changed the auto-hide setting.
    pub autohide_prev: Option<bool>,
}

pub fn state_path() -> PathBuf {
    util::user_dir().join("state.json")
}

pub fn load_state() -> PersistedState {
    fs::read_to_string(state_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_state(s: &PersistedState) {
    let p = state_path();
    if let Some(d) = p.parent() {
        let _ = fs::create_dir_all(d);
    }
    if let Ok(j) = serde_json::to_string(s) {
        let _ = fs::write(p, j);
    }
}

pub fn primary() -> HWND {
    let c = wide("Shell_TrayWnd");
    unsafe { FindWindowW(c.as_ptr(), null()) }
}

unsafe extern "system" fn collect_secondary(h: HWND, lp: LPARAM) -> BOOL {
    let mut buf = [0u16; 64];
    let n = GetClassNameW(h, buf.as_mut_ptr(), buf.len() as i32);
    if n > 0 && from_wide(&buf[..n as usize]) == "Shell_SecondaryTrayWnd" {
        let v = &mut *(lp as *mut Vec<HWND>);
        v.push(h);
    }
    1
}

/// `Shell_TrayWnd` plus every `Shell_SecondaryTrayWnd`.
pub fn windows() -> Vec<HWND> {
    let mut v: Vec<HWND> = Vec::new();
    let p = primary();
    if !p.is_null() {
        v.push(p);
    }
    unsafe {
        EnumWindows(Some(collect_secondary), &mut v as *mut _ as LPARAM);
    }
    v
}

pub fn is_taskbar(h: HWND) -> bool {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(h, buf.as_mut_ptr(), buf.len() as i32) };
    if n <= 0 {
        return false;
    }
    let c = from_wide(&buf[..n as usize]);
    c == "Shell_TrayWnd" || c == "Shell_SecondaryTrayWnd"
}

pub fn set_visible(visible: bool) {
    for h in windows() {
        unsafe {
            ShowWindow(h, if visible { SW_SHOWNA } else { SW_HIDE });
        }
    }
}

fn appbar() -> APPBARDATA {
    let mut abd: APPBARDATA = unsafe { std::mem::zeroed() };
    abd.cbSize = std::mem::size_of::<APPBARDATA>() as u32;
    abd.hWnd = primary();
    abd
}

pub fn get_autohide() -> bool {
    let mut abd = appbar();
    let s = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut abd) } as u32;
    s & ABS_AUTOHIDE != 0
}

pub fn set_autohide(on: bool) {
    let mut abd = appbar();
    abd.lParam = if on { ABS_AUTOHIDE } else { ABS_ALWAYSONTOP } as LPARAM;
    unsafe {
        SHAppBarMessage(ABM_SETSTATE, &mut abd);
    }
}

/// Show the taskbar and undo the auto-hide fallback, using only the persisted
/// state. Safe to call from anywhere: panic hook, WM_ENDSESSION, --restore.
pub fn restore_from_state() {
    let st = load_state();
    set_visible(true);
    if let Some(prev) = st.autohide_prev {
        set_autohide(prev);
        crate::log!("taskbar: restored auto-hide = {prev}");
    }
    save_state(&PersistedState::default());
}

/// Live taskbar controller used by the session.
pub struct Taskbar {
    pub hidden: bool,
    autohide_prev: Option<bool>,
    reshows: VecDeque<Instant>,
}

impl Taskbar {
    pub fn new() -> Self {
        let st = load_state();
        Taskbar {
            hidden: false,
            autohide_prev: st.autohide_prev,
            reshows: VecDeque::new(),
        }
    }

    fn persist(&self) {
        save_state(&PersistedState {
            taskbar_hidden: self.hidden,
            autohide_prev: self.autohide_prev,
        });
    }

    pub fn hide(&mut self) {
        self.hidden = true;
        // Persist first: if we die mid-way, recovery still knows to show it.
        self.persist();
        set_visible(false);
    }

    pub fn show(&mut self) {
        self.hidden = false;
        set_visible(true);
        if let Some(prev) = self.autohide_prev.take() {
            set_autohide(prev);
            crate::log!("taskbar: restored auto-hide = {prev}");
        }
        self.reshows.clear();
        self.persist();
    }

    /// Re-apply the current state (after an Explorer restart).
    pub fn reapply(&mut self) {
        if self.hidden {
            set_visible(false);
            if self.autohide_prev.is_some() {
                set_autohide(true);
            }
        } else {
            set_visible(true);
        }
    }

    /// Explorer showed the taskbar while we want it hidden. Hide it again; if
    /// that keeps happening, switch to the AppBar auto-hide fallback.
    pub fn on_reshown(&mut self) {
        if !self.hidden {
            return;
        }
        let now = Instant::now();
        self.reshows.push_back(now);
        while self
            .reshows
            .front()
            .is_some_and(|t| now.duration_since(*t) > Duration::from_secs(10))
        {
            self.reshows.pop_front();
        }
        if self.reshows.len() >= 3 && self.autohide_prev.is_none() {
            let prev = get_autohide();
            if !prev {
                self.autohide_prev = Some(prev);
                self.persist();
                set_autohide(true);
                crate::log!("taskbar: SW_HIDE not holding, enabled auto-hide fallback");
            }
        }
        set_visible(false);
    }
}
