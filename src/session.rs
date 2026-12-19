//! The login session: one hidden window, one message loop, no polling.
//!
//! Re-entrancy: window procedures and WinEvent callbacks can run nested inside
//! Win32 calls (SendMessage, TrackPopupMenu, ShowWindow on other processes'
//! windows). So callbacks never touch `Session`; they push an `Ev` onto a
//! thread-local queue, and the main loop drains it between messages.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT, POINT, WAIT_OBJECT_0, WPARAM,
};
use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{CreateEventW, CreateMutexW, INFINITE};
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey};
use windows_sys::Win32::UI::Shell::{
    ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_WARNING, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::config::{self, Config, Mode};
use crate::control::COPYDATA_MAGIC;
use crate::taskbar::{self, Taskbar};
use crate::util::{self, wide};
use crate::cover::Cover;
use crate::{hdr, hotkey, settings, steam};

const WM_TRAY: u32 = WM_APP + 1;
const HOTKEY_ID: i32 = 1;

const T_RESTART: usize = 1; // watchdog: 2 s after Steam died
const T_GRACE: usize = 2; // Big Picture went away: confirm before switching
const T_AWAIT_TIMEOUT: usize = 3; // stop waiting for the Big Picture window
const T_COVER: usize = 4; // cover screen safety timeout
const T_HOME_RESTART: usize = 5; // home screen died: start it again
const T_COVER_OFF: usize = 6; // home screen up: drop the splash a moment later
const T_VD_GUARD: usize = 7; // just after entering Game Mode: stay on the console desktop

/// Exiting Big Picture twice within this many seconds goes to the desktop.
const EXIT_TWICE_SECS: u64 = 15;

const MENU_GAMEMODE: usize = 1;
const MENU_START_GAMEMODE: usize = 2;
const MENU_START_DESKTOP: usize = 3;
const MENU_LOGS: usize = 4;
const MENU_EXIT: usize = 5;

#[derive(Debug)]
enum Ev {
    Command(String),
    Hotkey,
    Quit,
    QueryEndSession,
    SteamExited,
    HomeExited,
    Timer(usize),
    TaskbarCreated,
    TrayMenu,
    TrayActivate,
    WinEvent { event: u32, hwnd: HWND },
}

thread_local! {
    static QUEUE: RefCell<VecDeque<Ev>> = const { RefCell::new(VecDeque::new()) };
    static TASKBAR_CREATED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

fn push(ev: Ev) {
    QUEUE.with(|q| q.borrow_mut().push_back(ev));
}

fn pop() -> Option<Ev> {
    QUEUE.with(|q| q.borrow_mut().pop_front())
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_COPYDATA => {
            let cds = &*(lp as *const COPYDATASTRUCT);
            if cds.dwData == COPYDATA_MAGIC && !cds.lpData.is_null() && cds.cbData < 256 {
                let bytes = std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize);
                push(Ev::Command(String::from_utf8_lossy(bytes).into_owned()));
                return 1;
            }
            0
        }
        WM_HOTKEY => {
            push(Ev::Hotkey);
            0
        }
        WM_TIMER => {
            push(Ev::Timer(wp));
            0
        }
        WM_TRAY => {
            match lp as u32 {
                WM_RBUTTONUP | WM_CONTEXTMENU => push(Ev::TrayMenu),
                WM_LBUTTONDBLCLK => push(Ev::TrayActivate),
                _ => {}
            }
            0
        }
        // Only logged: so a problem after sleep or a lock can be placed in time.
        WM_POWERBROADCAST => {
            match wp as u32 {
                PBT_APMSUSPEND => crate::log!("power: going to sleep ({})", crate::vdesk::describe()),
                PBT_APMRESUMEAUTOMATIC => crate::log!("power: awake again ({})", crate::vdesk::describe()),
                _ => {}
            }
            1
        }
        WM_WTSSESSION_CHANGE => {
            match wp as u32 {
                WTS_SESSION_LOCK => crate::log!("power: locked ({})", crate::vdesk::describe()),
                WTS_SESSION_UNLOCK => crate::log!("power: unlocked ({})", crate::vdesk::describe()),
                _ => {}
            }
            0
        }
        WM_QUERYENDSESSION => {
            push(Ev::QueryEndSession);
            1
        }
        WM_ENDSESSION => {
            if wp != 0 {
                // The process may be ended right after we return: restore now.
                crate::log!("session: WM_ENDSESSION, restoring taskbar");
                taskbar::restore_from_state();
                push(Ev::Quit);
            }
            0
        }
        WM_CLOSE | WM_DESTROY => {
            push(Ev::Quit);
            0
        }
        _ => {
            if msg != 0 && msg == TASKBAR_CREATED.with(|c| c.get()) {
                push(Ev::TaskbarCreated);
                return 0;
            }
            DefWindowProcW(h, msg, wp, lp)
        }
    }
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if hwnd.is_null() || id_object != OBJID_WINDOW || id_child != CHILDID_SELF as i32 {
        return;
    }
    push(Ev::WinEvent { event, hwnd });
}

fn hook(min: u32, max: u32, pid: u32) -> Option<HWINEVENTHOOK> {
    let h = unsafe {
        SetWinEventHook(
            min,
            max,
            null_mut(),
            Some(win_event_proc),
            pid,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        )
    };
    (!h.is_null()).then_some(h)
}

fn unhook_all(v: &mut Vec<HWINEVENTHOOK>) {
    for h in v.drain(..) {
        unsafe {
            UnhookWinEvent(h);
        }
    }
}

struct Session {
    cfg: Config,
    hwnd: HWND,
    session_id: u32,
    mode: Mode,
    steam_exe: Option<PathBuf>,
    taskbar: Taskbar,
    /// Steam process we wait on (GameMode only).
    steam_proc: Option<HANDLE>,
    /// Steam is being restarted on purpose (to read games SteamCMD installed).
    steam_restart: bool,
    bp: Option<HWND>,
    bp_hooks: Vec<HWINEVENTHOOK>,
    await_hooks: Vec<HWINEVENTHOOK>,
    /// Home mode: foreground changes, to catch a Big Picture window Steam
    /// opens by itself around a game (its "Big Picture Overlay from the desktop").
    fg_hooks: Vec<HWINEVENTHOOK>,
    taskbar_hooks: Vec<HWINEVENTHOOK>,
    deaths: VecDeque<Instant>,
    cover: Cover,
    last_bp_exit: Option<Instant>,
    /// Until Big Picture first appears (or Desktop): the cover may stay up longer.
    booting: bool,
    /// hearth-home.exe next to us, if installed and enabled.
    home_exe: Option<PathBuf>,
    /// The home screen process we wait on.
    home_proc: Option<HANDLE>,
    home_win: Option<HWND>,
    home_deaths: VecDeque<Instant>,
    /// The home screen kept crashing: use Big Picture for the rest of this session.
    home_failed: bool,
    tray: bool,
    ending: bool,
    exit: bool,
    /// Until when the console desktop is held (something pulling focus to
    /// desktop 1 right after the slide, e.g. a window still opening there).
    vd_guard_until: Option<Instant>,
    /// Steam held back until the home screen is up (sign-in only).
    steam_waiting: bool,
}

impl Session {
    // ----- home screen -----

    /// Game Mode shows Hearth's home screen rather than Big Picture.
    fn home_mode(&self) -> bool {
        self.home_exe.is_some() && !self.home_failed
    }

    fn set_home_proc(&mut self, h: Option<HANDLE>) {
        if let Some(old) = self.home_proc.take() {
            unsafe {
                CloseHandle(old);
            }
        }
        self.home_proc = h;
    }

    /// Start the home screen if it isn't running, then bring it up (or wait for its window).
    fn ensure_home(&mut self) {
        let Some(exe) = self.home_exe.clone() else { return };
        if self.home_proc.is_none() {
            let running = steam::find_pids(self.session_id, steam::HOME_EXE).into_iter().find_map(steam::open_for_wait);
            let h = running.or_else(|| steam::launch_with(&exe, "").map(|(h, _)| h));
            if self.booting {
                // Its window and graphics set-up took 8 s at sign-in: ahead of the rest.
                if let Some(p) = h {
                    util::set_high_priority(p, true);
                }
            }
            if h.is_none() {
                crate::log!("session: could not start the home screen");
            }
            self.set_home_proc(h);
        }
        match self.home_win.filter(|h| unsafe { IsWindow(*h) } != 0).or_else(steam::find_home_window) {
            Some(h) => self.home_found(h),
            None => self.start_awaiting(),
        }
    }

    /// Steam running quietly behind the home screen.
    fn start_steam_quietly(&mut self) {
        if !self.attach_running_steam() && !self.launch_steam() {
            crate::log!("session: Steam did not start; games will start it on launch");
        }
    }

    /// The console is up (or the desktop chosen): back to normal priority.
    fn end_booting(&mut self) {
        if !self.booting {
            return;
        }
        self.booting = false;
        util::set_own_priority(false);
        if let Some(p) = self.home_proc {
            util::set_high_priority(p, false);
        }
        crate::log!("session: started; back to normal priority");
        if std::mem::take(&mut self.steam_waiting) && self.mode == Mode::GameMode {
            self.start_steam_quietly();
        }
    }

    fn home_found(&mut self, h: HWND) {
        self.stop_awaiting();
        if self.home_win != Some(h) {
            crate::log!("session: home screen window {h:?}");
            self.home_win = Some(h);
        }
        // The home screen draws the same splash for its first frames. Keep ours
        // up a moment longer so the window can't show before it has painted.
        unsafe {
            SetTimer(self.hwnd, T_COVER_OFF, 500, None);
        }
        steam::focus(h);
        if self.fg_hooks.is_empty() {
            self.fg_hooks.extend(hook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, 0));
        }
        // Last: may start Steam, which takes a second.
        self.end_booting();
        util::trim_working_set();
    }

    fn on_home_exited(&mut self) {
        self.set_home_proc(None);
        self.home_win = None;
        if self.mode != Mode::GameMode || self.ending || !self.home_mode() {
            return;
        }
        let now = Instant::now();
        self.home_deaths.push_back(now);
        while self.home_deaths.front().is_some_and(|t| now.duration_since(*t) > Duration::from_secs(60)) {
            self.home_deaths.pop_front();
        }
        if self.home_deaths.len() >= 3 {
            crate::log!("session: home screen closed 3 times in 60 s; using Big Picture instead");
            self.home_failed = true;
            self.notify("Hearth", "The home screen keeps closing, so Steam Big Picture is used instead.");
            self.ensure_steam_ui();
            return;
        }
        crate::log!("session: home screen closed; starting it again");
        self.show_cover();
        unsafe {
            SetTimer(self.hwnd, T_HOME_RESTART, 1000, None);
        }
    }

    // ----- tray -----

    fn nid(&self) -> NOTIFYICONDATAW {
        let mut n: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        n.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        n.hWnd = self.hwnd;
        n.uID = 1;
        n
    }

    fn tray_add(&mut self) {
        if self.tray {
            return;
        }
        let mut n = self.nid();
        n.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        n.uCallbackMessage = WM_TRAY;
        n.hIcon = load_icon();
        copy_into(&mut n.szTip, "Hearth (Desktop): double-click for Game Mode");
        self.tray = unsafe { Shell_NotifyIconW(NIM_ADD, &n) } != 0;
    }

    fn tray_remove(&mut self) {
        if self.tray {
            let n = self.nid();
            unsafe {
                Shell_NotifyIconW(NIM_DELETE, &n);
            }
            self.tray = false;
        }
    }

    fn notify(&mut self, title: &str, text: &str) {
        crate::log!("notify: {title}: {text}");
        self.tray_add();
        let mut n = self.nid();
        n.uFlags = NIF_INFO;
        n.dwInfoFlags = NIIF_WARNING;
        copy_into(&mut n.szInfoTitle, title);
        copy_into(&mut n.szInfo, text);
        unsafe {
            Shell_NotifyIconW(NIM_MODIFY, &n);
        }
    }

    fn tray_menu(&mut self) {
        unsafe {
            let m = CreatePopupMenu();
            let item = |flags: u32, id: usize, text: &str| {
                let t = wide(text);
                AppendMenuW(m, flags, id, t.as_ptr());
            };
            let start = self.cfg.start_in;
            item(MF_STRING, MENU_GAMEMODE, "Return to Game Mode");
            AppendMenuW(m, MF_SEPARATOR, 0, null());
            item(MF_STRING | if start == Mode::GameMode { MF_CHECKED } else { 0 }, MENU_START_GAMEMODE, "Start in: Game Mode");
            item(MF_STRING | if start == Mode::Desktop { MF_CHECKED } else { 0 }, MENU_START_DESKTOP, "Start in: Desktop");
            AppendMenuW(m, MF_SEPARATOR, 0, null());
            item(MF_STRING, MENU_LOGS, "Open log folder");
            item(MF_STRING, MENU_EXIT, "Exit Hearth");
            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            SetForegroundWindow(self.hwnd);
            let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, pt.x, pt.y, 0, self.hwnd, null());
            PostMessageW(self.hwnd, WM_NULL, 0, 0);
            DestroyMenu(m);
            match cmd as usize {
                MENU_GAMEMODE => self.enter_gamemode(),
                MENU_START_GAMEMODE => self.set_start_in(Mode::GameMode),
                MENU_START_DESKTOP => self.set_start_in(Mode::Desktop),
                MENU_LOGS => {
                    let dir = util::wide_os(util::user_dir().as_os_str());
                    let verb = wide("open");
                    ShellExecuteW(null_mut(), verb.as_ptr(), dir.as_ptr(), null(), null(), SW_SHOWNORMAL);
                }
                MENU_EXIT => {
                    crate::log!("session: Exit chosen from tray");
                    self.exit = true;
                }
                _ => {}
            }
        }
    }

    fn set_start_in(&mut self, m: Mode) {
        match config::set_top_level_string(&config::user_path(), "start_in", m.as_str()) {
            Ok(()) => {
                self.cfg.start_in = m;
                crate::log!("session: start_in = {} (per user)", m.as_str());
            }
            Err(e) => crate::log!("session: could not save start_in: {e}"),
        }
    }

    // ----- hooks -----

    fn install_taskbar_hooks(&mut self) {
        unhook_all(&mut self.taskbar_hooks);
        let tb = taskbar::primary();
        if tb.is_null() {
            return;
        }
        let pid = steam::window_pid(tb);
        if let Some(h) = hook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, pid) {
            self.taskbar_hooks.push(h);
        }
    }

    fn start_awaiting(&mut self) {
        if !self.await_hooks.is_empty() {
            return;
        }
        // Global, but only until the window shows up (or 2 minutes pass).
        for (a, b) in [
            (EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW),
            (EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE),
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
        ] {
            if let Some(h) = hook(a, b, 0) {
                self.await_hooks.push(h);
            }
        }
        self.show_cover();
        unsafe {
            SetTimer(self.hwnd, T_AWAIT_TIMEOUT, 120_000, None);
        }
        crate::log!("session: waiting for the Big Picture window");
    }

    fn stop_awaiting(&mut self) {
        if !self.await_hooks.is_empty() {
            unhook_all(&mut self.await_hooks);
            unsafe {
                KillTimer(self.hwnd, T_AWAIT_TIMEOUT);
            }
        }
    }

    fn bp_found(&mut self, h: HWND) {
        self.stop_awaiting();
        unsafe {
            KillTimer(self.hwnd, T_GRACE);
        }
        if self.bp != Some(h) {
            unhook_all(&mut self.bp_hooks);
            let pid = steam::window_pid(h);
            if let Some(x) = hook(EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE, pid) {
                self.bp_hooks.push(x);
            }
            if let Some(x) = hook(EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZESTART, pid) {
                self.bp_hooks.push(x);
            }
            crate::log!("session: Big Picture window {h:?} (pid {pid}, class {:?})", steam::window_class(h));
            self.bp = Some(h);
        }
        self.end_booting();
        self.hide_cover();
        steam::focus(h);
        util::trim_working_set();
    }

    fn drop_bp(&mut self) {
        unhook_all(&mut self.bp_hooks);
        self.bp = None;
    }

    // ----- Steam process -----

    fn set_steam_proc(&mut self, h: Option<HANDLE>) {
        if let Some(old) = self.steam_proc.take() {
            unsafe {
                CloseHandle(old);
            }
        }
        self.steam_proc = h;
    }

    fn attach_running_steam(&mut self) -> bool {
        match steam::find_steam_pid(self.session_id).and_then(steam::open_for_wait) {
            Some(h) => {
                self.set_steam_proc(Some(h));
                true
            }
            None => false,
        }
    }

    fn launch_steam(&mut self) -> bool {
        let Some(exe) = self.steam_exe.clone() else { return false };
        let launched = if self.home_mode() { steam::launch_silent(&exe) } else { steam::launch_gamepadui(&exe) };
        match launched {
            Some((h, _)) => {
                self.set_steam_proc(Some(h));
                true
            }
            None => false,
        }
    }

    /// Make sure Steam is running and the Big Picture window is (or will be) up.
    /// In home mode: the home screen instead, with Steam running quietly behind it.
    fn ensure_steam_ui(&mut self) {
        if self.home_mode() {
            // Home first: Steam's CreateProcess alone takes about a second here.
            self.ensure_home();
            if self.booting && self.home_win.is_none() && !self.attach_running_steam() {
                // At sign-in Steam starts once the home screen is up: started
                // together, they slowed each other down.
                self.steam_waiting = true;
                crate::log!("session: Steam starts once the home screen is up");
            } else {
                self.start_steam_quietly();
            }
            return;
        }
        if self.attach_running_steam() {
            match steam::find_bp_window(&self.cfg) {
                Some(h) => self.bp_found(h),
                None => {
                    steam::open_bigpicture_with(self.steam_exe.as_deref());
                    self.start_awaiting();
                }
            }
        } else if self.launch_steam() {
            self.start_awaiting();
        } else {
            self.enter_desktop();
            self.notify("Hearth", "Could not start Steam. Staying on the desktop.");
        }
    }

    // ----- transitions -----

    fn enter_gamemode(&mut self) {
        if self.steam_exe.is_none() {
            self.steam_exe = steam::steam_exe();
        }
        if self.steam_exe.is_none() {
            crate::log!("session: Steam is not installed; staying in Desktop");
            self.enter_desktop();
            self.notify("Hearth", "Steam isn't installed, so Game Mode is unavailable.");
            return;
        }
        crate::log!("session: -> GameMode");
        self.mode = Mode::GameMode;
        // Prototype: Game Mode on a virtual desktop of its own.
        let vd = crate::vdesk::enabled();
        let ui_up = if self.home_mode() {
            steam::find_home_window().is_some()
        } else {
            steam::find_bp_window(&self.cfg).is_some()
        };
        if !ui_up {
            self.show_cover(); // before the taskbar disappears, so nothing flashes
            // One cover window waits on the console desktop, the other stays here,
            // so the slide shows the splash on both sides.
            if vd {
                let _ = self.cover.move_to_console();
            }
        }
        let landed = vd && crate::vdesk::to_console();
        if vd {
            // Also when the slide didn't land (keys are dropped while an
            // administrator window is in front, or Explorer isn't ready at
            // sign-in): the guard keeps trying until it does.
            let secs = if self.booting || !landed { 30 } else { 8 };
            self.vd_guard_until = Some(Instant::now() + Duration::from_secs(secs));
            unsafe {
                SetTimer(self.hwnd, T_VD_GUARD, 500, None);
            }
        }
        // Again after the slide: a console desktop made just now.
        if vd && !ui_up && !self.cover.move_to_console() {
            crate::log!("vdesk: could not move the cover screen to the console desktop");
        }
        self.taskbar.hide();
        self.install_taskbar_hooks();
        self.tray_remove();
        self.ensure_steam_ui();
        util::trim_working_set();
    }

    fn enter_desktop(&mut self) {
        let was = self.mode;
        crate::log!("session: -> Desktop");
        self.mode = Mode::Desktop; // set first: our own minimize must not re-trigger
        unsafe {
            KillTimer(self.hwnd, T_GRACE);
            KillTimer(self.hwnd, T_RESTART);
        }
        self.stop_awaiting();
        self.hide_cover();
        self.end_booting();
        self.last_bp_exit = None;
        unhook_all(&mut self.taskbar_hooks);
        // Prototype: slide back to the desktop Game Mode came from; the home
        // screen and Big Picture stay as they are on the console desktop.
        //
        // `was` alone isn't enough: the home screen can come back without us
        // (Alt+Tab, Win+Ctrl+Left, its taskbar button) or a slide can fail, and
        // then "Switch to desktop" did nothing, for good. Look at the screen.
        let vd = crate::vdesk::enabled();
        let leave = must_leave(was, vd, vd && crate::vdesk::off_console(), self.ui_showing());
        if leave && was == Mode::Desktop {
            crate::log!("session: already in Desktop, but the home screen is showing; leaving it");
        } else if !leave {
            crate::log!("session: nothing to leave (was {was:?}, {})", crate::vdesk::describe());
        }
        let slid = leave && vd && crate::vdesk::to_desktop();
        if leave && !slid {
            let bp = self.bp.or_else(|| steam::find_bp_window(&self.cfg));
            if let Some(h) = bp {
                if unsafe { IsWindow(h) != 0 && IsWindowVisible(h) != 0 && IsIconic(h) == 0 } {
                    steam::minimize(h);
                }
            }
            // The home screen stays running (instant return), just out of the way.
            if let Some(h) = self.home_win.or_else(steam::find_home_window) {
                if unsafe { IsWindow(h) != 0 && IsWindowVisible(h) != 0 && IsIconic(h) == 0 } {
                    steam::minimize(h);
                }
            }
        }
        self.drop_bp();
        self.set_steam_proc(None);
        self.taskbar.show();
        self.tray_add();
        util::trim_working_set();
    }

    /// The home screen or Big Picture is open and not minimized (with Slide:
    /// perhaps on the console desktop, out of sight).
    fn ui_showing(&self) -> bool {
        let up = |h: HWND| unsafe { IsWindow(h) != 0 && IsWindowVisible(h) != 0 && IsIconic(h) == 0 };
        self.home_win.filter(|h| up(*h)).or_else(steam::find_home_window).is_some_and(up)
            || self.bp.or_else(|| steam::find_bp_window(&self.cfg)).is_some_and(up)
    }

    fn toggle(&mut self) {
        let home_in_front = steam::is_home_window(unsafe { GetForegroundWindow() });
        if self.mode == Mode::GameMode || home_in_front {
            self.enter_desktop();
        } else {
            self.enter_gamemode();
        }
    }

    // ----- events -----

    /// Close Steam and start it again, hidden (only in Game Mode with the home
    /// screen, where the watchdog would restart it anyway).
    fn restart_steam(&mut self) {
        if self.mode != Mode::GameMode || !self.home_mode() || self.steam_proc.is_none() {
            crate::log!("session: restart-steam ignored (not in home mode, or Steam not tracked)");
            return;
        }
        let Some(exe) = self.steam_exe.clone() else { return };
        crate::log!("session: restarting Steam for the home screen");
        self.steam_restart = true;
        let _ = std::process::Command::new(exe).arg("-shutdown").spawn();
    }

    fn on_steam_exited(&mut self) {
        self.set_steam_proc(None);
        self.drop_bp();
        if self.mode != Mode::GameMode || self.ending {
            return;
        }
        if self.steam_restart {
            crate::log!("session: Steam closed for its restart; starting it again in 3 s");
            unsafe {
                SetTimer(self.hwnd, T_RESTART, 3000, None);
            }
            return;
        }
        if !self.cfg.watchdog_enabled {
            crate::log!("session: Steam exited (watchdog off) -> Desktop");
            self.enter_desktop();
            return;
        }
        crate::log!("session: Steam exited; checking again in 2 s");
        if !self.home_mode() {
            self.show_cover(); // the home screen stays up on its own
        }
        unsafe {
            SetTimer(self.hwnd, T_RESTART, 2000, None);
        }
    }

    fn on_restart_timer(&mut self) {
        if self.mode != Mode::GameMode || self.ending {
            return;
        }
        if std::mem::take(&mut self.steam_restart) {
            if !self.attach_running_steam() && !self.launch_steam() {
                crate::log!("session: Steam did not start after its restart");
            }
            return;
        }
        if self.attach_running_steam() {
            // Steam restarted itself (e.g. an update).
            crate::log!("session: Steam is back on its own");
            if self.home_mode() {
                return;
            }
            match steam::find_bp_window(&self.cfg) {
                Some(h) => self.bp_found(h),
                None => {
                    steam::open_bigpicture_with(self.steam_exe.as_deref());
                    self.start_awaiting();
                }
            }
            return;
        }
        let now = Instant::now();
        let window = Duration::from_secs(self.cfg.window_seconds);
        self.deaths.push_back(now);
        while self.deaths.front().is_some_and(|t| now.duration_since(*t) > window) {
            self.deaths.pop_front();
        }
        if self.deaths.len() as u32 >= self.cfg.max_restarts {
            crate::log!("session: Steam died {} times in {} s; giving up", self.deaths.len(), self.cfg.window_seconds);
            self.deaths.clear();
            self.enter_desktop();
            self.notify("Hearth", "Steam keeps closing, so Hearth switched to the desktop.");
            return;
        }
        crate::log!("session: restarting Steam ({} death(s) in window)", self.deaths.len());
        if self.launch_steam() {
            if !self.home_mode() {
                self.start_awaiting();
            }
        } else {
            // Counts as another death; the max_restarts limit still bounds it.
            crate::log!("session: Steam did not start; retrying in 2 s");
            unsafe {
                SetTimer(self.hwnd, T_RESTART, 2000, None);
            }
        }
    }

    /// Big Picture closed, hid or minimized a moment ago: decide whether that
    /// was the user leaving Game Mode.
    fn on_grace_timer(&mut self) {
        if self.mode != Mode::GameMode {
            return;
        }
        // Steam itself gone: the watchdog handles it.
        let steam_alive = self.steam_proc.is_some() && steam::find_steam_pid(self.session_id).is_some();
        if !steam_alive {
            return;
        }
        if self.home_mode() {
            // Big Picture was opened from the home screen. Whether it was
            // closed or minimized, go back to the home screen (unless a game
            // is in front, or Big Picture came back).
            if let Some(h) = self.bp {
                unsafe {
                    if IsWindow(h) != 0 && IsWindowVisible(h) != 0 {
                        if IsIconic(h) == 0 || steam::foreground_is_app(h) {
                            return;
                        }
                    } else {
                        self.drop_bp();
                    }
                }
            }
            crate::log!("session: Big Picture left; back to the home screen");
            self.ensure_home();
            return;
        }
        if let Some(h) = self.bp {
            unsafe {
                if IsWindow(h) != 0 && IsWindowVisible(h) != 0 {
                    if IsIconic(h) == 0 {
                        return; // came back
                    }
                    // Minimized, not closed. If an app (a game) is in front, leave it.
                    if steam::foreground_is_app(h) {
                        crate::log!("session: Big Picture minimized behind another app; staying in GameMode");
                        return;
                    }
                    crate::log!("session: Big Picture minimized with nothing in front; restoring it");
                    self.bp_found(h);
                    return;
                }
            }
        }
        if let Some(h) = steam::find_bp_window(&self.cfg) {
            if unsafe { IsIconic(h) } == 0 {
                self.bp_found(h);
                return;
            }
        }
        // Big Picture was closed inside Steam ("Exit Big Picture" / "Switch to Desktop").
        let now = Instant::now();
        let twice = self
            .last_bp_exit
            .is_some_and(|t| now.duration_since(t) < Duration::from_secs(EXIT_TWICE_SECS));
        if !self.cfg.reopen_on_exit || twice {
            self.last_bp_exit = None;
            crate::log!("session: Big Picture was exited inside Steam{} -> Desktop", if twice { " twice" } else { "" });
            self.enter_desktop();
            return;
        }
        self.last_bp_exit = Some(now);
        crate::log!("session: Big Picture was exited inside Steam; reopening (exit again within {EXIT_TWICE_SECS} s for the desktop)");
        self.show_cover();
        steam::open_bigpicture_with(self.steam_exe.as_deref());
        self.start_awaiting();
    }

    // ----- cover screen -----

    fn show_cover(&mut self) {
        if !self.cfg.cover_enabled || self.mode != Mode::GameMode {
            return;
        }
        if !self.cover.visible {
            crate::log!("session: cover screen on");
        }
        self.cover.show();
        unsafe {
            let secs = if self.booting { self.cfg.cover_boot_timeout_seconds } else { self.cfg.cover_timeout_seconds };
            SetTimer(self.hwnd, T_COVER, secs * 1000, None);
        }
    }

    fn hide_cover(&mut self) {
        if self.cover.visible {
            crate::log!("session: cover screen off");
        }
        self.cover.hide();
        unsafe {
            KillTimer(self.hwnd, T_COVER);
        }
    }

    fn on_win_event(&mut self, event: u32, hwnd: HWND) {
        if !self.taskbar_hooks.is_empty() && event == EVENT_OBJECT_SHOW && self.taskbar.hidden && taskbar::is_taskbar(hwnd) {
            self.taskbar.on_reshown();
            return;
        }
        if self.mode != Mode::GameMode {
            return;
        }
        if !self.await_hooks.is_empty()
            && matches!(event, EVENT_OBJECT_SHOW | EVENT_OBJECT_NAMECHANGE | EVENT_SYSTEM_FOREGROUND)
            && unsafe { IsWindowVisible(hwnd) } != 0
        {
            if steam::is_bp_window(hwnd, &self.cfg) {
                self.bp_found(hwnd);
                return;
            }
            if self.home_mode() && steam::is_home_window(hwnd) {
                self.home_found(hwnd);
                return;
            }
        }
        // Home mode: Steam opened Big Picture by itself (we didn't ask: no
        // window adopted, not waiting for one). Keep it out of the way: the
        // game, or the home screen, stays in front.
        if event == EVENT_SYSTEM_FOREGROUND
            && self.home_mode()
            && self.bp.is_none()
            && self.await_hooks.is_empty()
            && steam::is_bp_window(hwnd, &self.cfg)
        {
            let game = steam::running_app_id();
            crate::log!("session: Big Picture came forward by itself (game {game}); minimizing it");
            unsafe {
                ShowWindow(hwnd, SW_MINIMIZE);
            }
            if game == 0 {
                if let Some(h) = self.home_win {
                    steam::focus(h);
                }
            }
            return;
        }
        if self.bp == Some(hwnd) {
            match event {
                EVENT_OBJECT_DESTROY => {
                    crate::log!("session: Big Picture window destroyed");
                    self.drop_bp();
                    self.start_awaiting(); // catch a replacement window
                }
                EVENT_OBJECT_HIDE => crate::log!("session: Big Picture window hidden"),
                EVENT_SYSTEM_MINIMIZESTART => crate::log!("session: Big Picture window minimized"),
                _ => return,
            }
            unsafe {
                SetTimer(self.hwnd, T_GRACE, 750, None);
            }
        }
    }

    fn handle(&mut self, ev: Ev) {
        match ev {
            Ev::Command(c) => {
                crate::log!("session: command {c:?}");
                match c.as_str() {
                    "gamemode" => self.enter_gamemode(),
                    "desktop" => self.enter_desktop(),
                    "toggle" => self.toggle(),
                    // From the home screen's menu.
                    "bigpicture" => {
                        if self.mode == Mode::GameMode {
                            steam::open_bigpicture_with(self.steam_exe.as_deref());
                            self.start_awaiting();
                        } else {
                            steam::open_bigpicture_with(self.steam_exe.as_deref());
                        }
                    }
                    // The home screen saw a game exit. Only in Game Mode: on the
                    // desktop, a game ending must not pull the home screen up.
                    "game-ended" => {
                        let home = self.home_win.unwrap_or(null_mut());
                        if self.mode != Mode::GameMode || !self.home_mode() {
                        } else if steam::foreground_is_app(home) && !steam::foreground_is_launcher() {
                            // Something else is in front (a game's own launcher waiting
                            // for "Play", another game): don't pull the home screen over it.
                            crate::log!("session: game ended, but another app is in front; leaving it");
                        } else {
                            // Close a Big Picture window Steam left behind after the game.
                            if self.bp.is_none() && self.await_hooks.is_empty() && steam::find_bp_window(&self.cfg).is_some() {
                                steam::close_bigpicture();
                            }
                            self.ensure_home();
                        }
                    }
                    // The user asked for the home screen (View + Menu held in an app opened from it).
                    "home" => {
                        if self.mode == Mode::GameMode && self.home_mode() {
                            self.ensure_home();
                        } else if self.mode == Mode::Desktop {
                            // The Xbox button on the desktop: back to Game Mode.
                            self.enter_gamemode();
                        }
                    }
                    "restart-steam" => self.restart_steam(),
                    "quit" => self.exit = true,
                    _ => {}
                }
            }
            Ev::Hotkey => self.toggle(),
            Ev::TrayActivate => self.enter_gamemode(),
            Ev::TrayMenu => self.tray_menu(),
            Ev::Quit => self.exit = true,
            Ev::QueryEndSession => {
                crate::log!("session: Windows is ending the session");
                self.ending = true;
            }
            Ev::SteamExited => self.on_steam_exited(),
            Ev::HomeExited => self.on_home_exited(),
            Ev::Timer(id) => {
                unsafe {
                    KillTimer(self.hwnd, id);
                }
                match id {
                    T_RESTART => self.on_restart_timer(),
                    T_GRACE => self.on_grace_timer(),
                    T_HOME_RESTART => {
                        if self.mode == Mode::GameMode && self.home_mode() {
                            self.ensure_home();
                        }
                    }
                    T_VD_GUARD => {
                        let live = self.mode == Mode::GameMode && self.vd_guard_until.is_some_and(|t| Instant::now() < t);
                        if !live {
                            self.vd_guard_until = None;
                        } else {
                            if crate::vdesk::off_console() {
                                let fg = unsafe { GetForegroundWindow() };
                                let mut pid = 0u32;
                                unsafe { GetWindowThreadProcessId(fg, &mut pid) };
                                let who = steam::process_name(pid).unwrap_or_default();
                                crate::log!("vdesk: not on the console desktop (foreground: {who}); sliding there");
                                if crate::vdesk::to_console() {
                                    if !self.cover.move_to_console() {
                                        crate::log!("vdesk: could not move the cover screen to the console desktop");
                                    }
                                    if let Some(h) = self.home_win.filter(|h| unsafe { IsWindow(*h) } != 0) {
                                        steam::focus(h);
                                    }
                                }
                            }
                            unsafe {
                                SetTimer(self.hwnd, T_VD_GUARD, 500, None);
                            }
                        }
                    }
                    T_COVER_OFF => {
                        unsafe {
                            KillTimer(self.hwnd, T_COVER_OFF);
                        }
                        self.hide_cover();
                    }
                    T_COVER => {
                        crate::log!("session: cover screen timed out; showing what is behind it");
                        self.hide_cover();
                        self.end_booting();
                    }
                    T_AWAIT_TIMEOUT => {
                        crate::log!("session: Big Picture window did not appear within 2 minutes; stopped waiting");
                        unhook_all(&mut self.await_hooks);
                        util::trim_working_set();
                    }
                    _ => {}
                }
            }
            Ev::TaskbarCreated => {
                crate::log!("session: Explorer restarted; re-applying taskbar state");
                self.tray = false;
                self.taskbar.reapply();
                if self.mode == Mode::GameMode {
                    self.install_taskbar_hooks();
                } else {
                    self.tray_add();
                }
            }
            Ev::WinEvent { event, hwnd } => self.on_win_event(event, hwnd),
        }
    }

    fn shutdown(&mut self) {
        unhook_all(&mut self.fg_hooks);
        crate::log!("session: exiting");
        self.stop_awaiting();
        unhook_all(&mut self.bp_hooks);
        unhook_all(&mut self.taskbar_hooks);
        unsafe {
            UnregisterHotKey(self.hwnd, HOTKEY_ID);
        }
        self.taskbar.show();
        self.tray_remove();
        self.set_steam_proc(None);
        // Close the home screen with us (Windows does it anyway at sign-out).
        if !self.ending {
            if let Some(h) = self.home_win.or_else(steam::find_home_window) {
                unsafe {
                    PostMessageW(h, WM_CLOSE, 0, 0);
                }
            }
        }
        self.set_home_proc(None);
    }
}

/// Does "Switch to desktop" have something to leave? Always from Game Mode. In
/// Desktop only if the home screen is in fact showing; with Slide (`vd`), a home
/// screen on the console desktop while another desktop is shown isn't.
fn must_leave(was: Mode, vd: bool, off_console: bool, ui_showing: bool) -> bool {
    was == Mode::GameMode || (ui_showing && !(vd && off_console))
}

#[cfg(test)]
mod leave_tests {
    use super::*;

    #[test]
    fn leaves_what_is_on_screen() {
        // Game Mode: always.
        assert!(must_leave(Mode::GameMode, true, true, false));
        assert!(must_leave(Mode::GameMode, false, false, true));
        // Thought to be on the desktop, but the home screen is back in front.
        assert!(must_leave(Mode::Desktop, true, false, true));
        assert!(must_leave(Mode::Desktop, false, false, true));
        // Really on the desktop: the home screen waits on the console desktop.
        assert!(!must_leave(Mode::Desktop, true, true, true));
        // Nothing open (started in Desktop): don't slide or make a desktop.
        assert!(!must_leave(Mode::Desktop, true, false, false));
        assert!(!must_leave(Mode::Desktop, false, false, false));
    }
}

fn copy_into(dst: &mut [u16], s: &str) {
    let w: Vec<u16> = s.encode_utf16().take(dst.len() - 1).collect();
    dst[..w.len()].copy_from_slice(&w);
    dst[w.len()] = 0;
}

fn load_icon() -> HICON {
    unsafe {
        // Icon resource 1 from our own EXE, falling back to the stock icon.
        let h = LoadIconW(GetModuleHandleW(null()), 1 as _);
        if !h.is_null() {
            return h;
        }
        LoadIconW(null_mut(), IDI_APPLICATION)
    }
}

fn create_window() -> Option<HWND> {
    unsafe {
        let hinst = GetModuleHandleW(null());
        let class = wide(util::WINDOW_CLASS);
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(wndproc);
        wc.hInstance = hinst;
        wc.lpszClassName = class.as_ptr();
        if RegisterClassW(&wc) == 0 {
            return None;
        }
        // A real (hidden) top-level window, not message-only: TaskbarCreated
        // is only broadcast to top-level windows.
        let h = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.as_ptr(),
            class.as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            hinst,
            null(),
        );
        if !h.is_null() {
            // Lock and unlock, for the log (0: this session only).
            windows_sys::Win32::System::RemoteDesktop::WTSRegisterSessionNotification(h, 0);
        }
        (!h.is_null()).then_some(h)
    }
}

/// Run the session. `forced` overrides `start_in` (from --gamemode/--desktop).
pub fn run(forced: Option<Mode>) -> i32 {
    let sid = util::session_id();
    let sa = util::object_security();
    let sa_ptr = sa.as_ref().map_or(null(), |s| s as *const _);

    // Single instance per Windows session.
    let mname = wide(&util::mutex_name(sid));
    let mutex = unsafe { CreateMutexW(sa_ptr, 0, mname.as_ptr()) };
    if mutex.is_null() || unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        crate::log!("session: another instance is already running in session {sid}");
        return 0;
    }
    let qname = wide(&util::quit_event_name(sid));
    let quit_event = unsafe { CreateEventW(sa_ptr, 1, 0, qname.as_ptr()) };

    crate::log!("session: starting (session {sid}, v{})", env!("CARGO_PKG_VERSION"));

    let t0 = Instant::now();
    // Ahead of everything else starting at sign-in, until the console is up.
    util::set_own_priority(true);
    // Splash first, on its own thread, before even the config: at sign-in on
    // this PC reading it took 4 s, and the rest (taskbar recovery, settings,
    // HDR, our own window) seconds more. Taken down again below if the config
    // says to start on the desktop or without the splash.
    let mut cover = Cover::new();
    if forced != Some(Mode::Desktop) {
        cover.show();
    }
    let cfg = config::load();
    crate::log!("session: config read (+{} ms)", t0.elapsed().as_millis());
    if !(cfg.cover_enabled && forced.unwrap_or(cfg.start_in) == Mode::GameMode) && cover.visible {
        cover.hide();
    }

    // Recover from a previous hard kill.
    let st = taskbar::load_state();
    if st.taskbar_hidden || st.autohide_prev.is_some() {
        crate::log!("session: previous run left the taskbar hidden; restoring first");
        taskbar::restore_from_state();
    }

    crate::log!("session: config {cfg:?}");
    settings::apply_user_if_needed();
    settings::apply_xbox_button_if_needed();

    if cfg.hdr_ensure_on {
        let n = hdr::ensure_on();
        if n > 0 {
            crate::log!("session: HDR switched on for {n} display(s)");
        }
    }

    let Some(hwnd) = create_window() else {
        crate::log!("session: could not create window");
        return 1;
    };
    TASKBAR_CREATED.with(|c| c.set(unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) }));
    // Let Explorer (medium IL) deliver TaskbarCreated even if we run elevated.
    unsafe {
        ChangeWindowMessageFilterEx(hwnd, TASKBAR_CREATED.with(|c| c.get()), MSGFLT_ALLOW, null_mut());
    }

    let mut s = Session {
        cfg: cfg.clone(),
        hwnd,
        session_id: sid,
        mode: Mode::Desktop,
        steam_exe: steam::steam_exe(),
        taskbar: Taskbar::new(),
        steam_proc: None,
        steam_restart: false,
        bp: None,
        bp_hooks: Vec::new(),
        await_hooks: Vec::new(),
        fg_hooks: Vec::new(),
        taskbar_hooks: Vec::new(),
        deaths: VecDeque::new(),
        cover,
        last_bp_exit: None,
        booting: true,
        home_exe: if cfg.home_enabled {
            std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|d| d.join(steam::HOME_EXE)))
                .filter(|p| p.is_file())
        } else {
            None
        },
        home_proc: None,
        home_win: None,
        home_deaths: VecDeque::new(),
        home_failed: false,
        tray: false,
        ending: false,
        exit: false,
        vd_guard_until: None,
        steam_waiting: false,
    };

    match hotkey::parse(&cfg.hotkey) {
        Some((mods, vk)) => {
            if unsafe { RegisterHotKey(hwnd, HOTKEY_ID, mods, vk) } == 0 {
                crate::log!("session: hotkey {} is taken by another app", cfg.hotkey);
                s.notify("Hearth", &format!("Hotkey {} is in use by another app.", cfg.hotkey));
            }
        }
        None => crate::log!("session: invalid hotkey {:?}", cfg.hotkey),
    }

    crate::log!("session: set up in {} ms", t0.elapsed().as_millis());
    match forced.unwrap_or(cfg.start_in) {
        Mode::GameMode => s.enter_gamemode(),
        Mode::Desktop => s.enter_desktop(),
    }

    // ----- message loop -----
    'outer: loop {
        let mut handles: Vec<HANDLE> = Vec::with_capacity(3);
        if !quit_event.is_null() {
            handles.push(quit_event);
        }
        let steam_idx = s.steam_proc.map(|h| {
            handles.push(h);
            handles.len() - 1
        });
        let home_idx = s.home_proc.map(|h| {
            handles.push(h);
            handles.len() - 1
        });
        let r = unsafe {
            MsgWaitForMultipleObjectsEx(handles.len() as u32, handles.as_ptr(), INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
        };
        let idx = r.wrapping_sub(WAIT_OBJECT_0) as usize;
        if idx < handles.len() {
            if handles[idx] == quit_event {
                crate::log!("session: quit event signalled");
                push(Ev::Quit);
            } else if Some(idx) == steam_idx {
                push(Ev::SteamExited);
            } else if Some(idx) == home_idx {
                push(Ev::HomeExited);
            }
        }
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    push(Ev::Quit);
                    break;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        while let Some(ev) = pop() {
            s.handle(ev);
            if s.exit {
                break 'outer;
            }
        }
    }

    s.shutdown();
    unsafe {
        DestroyWindow(hwnd);
        if !quit_event.is_null() {
            CloseHandle(quit_event);
        }
        CloseHandle(mutex);
    }
    0
}
