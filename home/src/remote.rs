//! The controller while something other than the home screen is in front
//! (the pad thread in input.rs only reads it while the home screen is).
//!
//! - Holding View + Menu for 1 s brings the home screen back, from any app
//!   (browser, a launcher, the Xbox app). Not while a game runs: games own
//!   the controller, and Steam's Guide button covers them.
//! - Apps and files opened from the Files / Apps views: the first window
//!   that comes up is maximized (unless it's already full screen, like a
//!   game) and from then on that app gets the same pointer controls as the
//!   browser, with B as Escape.
//! - The desktop and any other window (no game running): the same pointer
//!   controls, plus D-pad = arrow keys, Menu = Start menu, View = Task View.
//!   Not over a window covering the whole screen that isn't ours (a game the
//!   home screen didn't start), so a game never gets a moving mouse.
//! - While the web browser is in front, the controller drives it: left stick
//!   moves the pointer, A clicks, B goes back, right stick scrolls, LB / RB
//!   switch tabs, X right-clicks, Y opens the controller keyboard (osk.rs).
//!
//! Polls XInput 4 times a second while idle, 60 times while driving the
//! browser; nothing at all while the home screen is in front or a game runs.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP, MOUSEEVENTF_HWHEEL,
    MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
    MOUSEEVENTF_WHEEL, MOUSEINPUT, VIRTUAL_KEY, VK_BROWSER_BACK, VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_LWIN, VK_RIGHT,
    VK_SHIFT, VK_TAB, VK_UP, KEYEVENTF_EXTENDEDKEY,
};
use windows_sys::Win32::UI::Input::XboxController::{XInputGetState, XINPUT_STATE};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT};
use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindow, PeekMessageW, MSG, PM_REMOVE, WM_HOTKEY};

use crate::{osk, system};

/// Set while the built-in browser (webview.rs) is open in the home screen.
pub static EMBEDDED: AtomicBool = AtomicBool::new(false);
/// An app or file was just opened from the home screen: the next window in front (until then) is its.
static EXPECT_UNTIL: Mutex<Option<Instant>> = Mutex::new(None);
/// Exe names of apps opened that way: the controller is a pointer over them.
static APP_EXES: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn expect_app() {
    *EXPECT_UNTIL.lock().unwrap() = Some(Instant::now() + Duration::from_secs(20));
}

/// The window that came up for an app opened from the home screen.
fn adopt(name: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowLongW, IsZoomed, ShowWindow, GWL_STYLE, SW_MAXIMIZE, WS_MAXIMIZEBOX};
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_null() || BROWSERS.contains(&name) {
        return;
    }
    let (off, on) = pointer_lists();
    if !pointer_for(name, &off, &on) {
        system::log(&format!("remote: {name} opened from the home screen; it takes the controller itself"));
        return;
    }
    if system::covers_monitor(fg as usize) {
        system::log(&format!("remote: {name} opened full screen; the controller is left to it"));
        return;
    }
    unsafe {
        if IsZoomed(fg) == 0 && GetWindowLongW(fg, GWL_STYLE) as u32 & WS_MAXIMIZEBOX != 0 {
            ShowWindow(fg, SW_MAXIMIZE);
        }
    }
    let mut v = APP_EXES.lock().unwrap();
    if !v.iter().any(|x| x == name) {
        v.push(name.to_string());
    }
    system::log(&format!("remote: {name} opened from the home screen; pointer controls"));
}

/// Set while the built-in view shows a file from Files (a video, PDF…): B closes it.
pub static VIEWER: AtomicBool = AtomicBool::new(false);
/// Set while the home screen wants text typed with the controller keyboard (a Wi-Fi password).
pub static TYPING: AtomicBool = AtomicBool::new(false);

/// What the controller asks of the built-in browser.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum BrowserCmd {
    Back,
    Forward,
    Close,
    Address,
}

static CMDS: Mutex<Vec<BrowserCmd>> = Mutex::new(Vec::new());

/// The in-game overlay was asked for (a short Xbox press during a game).
static OVERLAY_REQ: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn request_overlay() {
    OVERLAY_REQ.store(true, Ordering::Relaxed);
    if let Some(ctx) = WAKER.get() {
        ctx.request_repaint();
    }
}

/// View + RB was pressed during a game: a screenshot.
static SHOT_REQ: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn request_screenshot() {
    SHOT_REQ.store(true, Ordering::Relaxed);
    if let Some(ctx) = WAKER.get() {
        ctx.request_repaint();
    }
}

pub fn take_screenshot_request() -> bool {
    SHOT_REQ.swap(false, Ordering::Relaxed)
}

/// When the Xbox button brought Game Mode back from the desktop with a game
/// running: the home screen goes straight back into the game (for a few seconds).
static RESUME_UNTIL: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);

fn request_resume() {
    *RESUME_UNTIL.lock().unwrap() = Some(Instant::now() + Duration::from_secs(5));
}

pub fn take_resume_request() -> bool {
    RESUME_UNTIL.lock().unwrap().take().is_some_and(|t| Instant::now() < t)
}

pub fn take_overlay_request() -> bool {
    OVERLAY_REQ.swap(false, Ordering::Relaxed)
}

/// The press that opened the overlay became a hold (home): close it again.
static OVERLAY_CANCEL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn cancel_overlay() {
    OVERLAY_CANCEL.store(true, Ordering::Relaxed);
    if let Some(ctx) = WAKER.get() {
        ctx.request_repaint();
    }
}

pub fn take_overlay_cancel() -> bool {
    OVERLAY_CANCEL.swap(false, Ordering::Relaxed)
}
static WAKER: OnceLock<eframe::egui::Context> = OnceLock::new();

/// Let commands wake the home screen's UI.
pub fn set_waker(ctx: eframe::egui::Context) {
    let _ = WAKER.set(ctx);
}

pub fn take_browser_cmds() -> Vec<BrowserCmd> {
    CMDS.lock().map(|mut v| std::mem::take(&mut *v)).unwrap_or_default()
}

pub fn send_cmd(c: BrowserCmd) {
    if let Ok(mut v) = CMDS.lock() {
        v.push(c);
    }
    if let Some(ctx) = WAKER.get() {
        ctx.request_repaint();
    }
}

const A: u16 = 0x1000;
const B: u16 = 0x2000;
const X: u16 = 0x4000;
const Y: u16 = 0x8000;
const LS: u16 = 0x0040;
const LB: u16 = 0x0100;
const RB: u16 = 0x0200;
const START: u16 = 0x0010;
const BACK: u16 = 0x0020;
/// The game's window, saved when the controller left it for the home screen,
/// so Resume can bring that exact window back.
pub static GAME_WINDOW: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn save_game_window() {
    let w = unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() } as usize;
    if w != 0 {
        GAME_WINDOW.store(w, Ordering::Relaxed);
    }
}

const RETURN_HOLD: Duration = Duration::from_millis(1000);
const DEADZONE: f32 = 0.24;

const BROWSERS: &[&str] = &["msedge.exe", "chrome.exe", "brave.exe", "firefox.exe", "opera.exe", "vivaldi.exe"];

/// Apps that take the controller themselves: no pointer over them (the Xbox
/// app is built for it). More can be added or taken away in home.ini:
/// `pointer_off=app.exe;other.exe` (no pointer) and `pointer_on=app.exe`
/// (pointer even though listed here).
const OWN_CONTROLLER: &[&str] = &["xboxpcapp.exe", "xboxpcappce.exe", "xbox.exe", "gamebar.exe", "gamebarftserver.exe"];

/// Does the controller become a mouse over this app? Yes, unless it handles
/// the controller itself (the built-in list, `off`) and the owner hasn't said
/// otherwise (`on`). `off` and `on` are lower-case exe names.
fn pointer_for(exe: &str, off: &[String], on: &[String]) -> bool {
    if on.iter().any(|x| x == exe) {
        return true;
    }
    !(OWN_CONTROLLER.contains(&exe) || off.iter().any(|x| x == exe))
}

fn exe_list(v: &str) -> Vec<String> {
    v.split([';', ',']).map(|x| x.trim().to_ascii_lowercase()).filter(|x| !x.is_empty()).collect()
}

/// The owner's two lists from home.ini, re-read every few seconds.
fn pointer_lists() -> (Vec<String>, Vec<String>) {
    static CACHE: Mutex<Option<(Instant, Vec<String>, Vec<String>)>> = Mutex::new(None);
    let mut c = CACHE.lock().unwrap();
    if let Some((t, a, b)) = c.as_ref() {
        if t.elapsed() < Duration::from_secs(5) {
            return (a.clone(), b.clone());
        }
    }
    let (a, b) = (exe_list(&crate::prefs::guide("pointer_off")), exe_list(&crate::prefs::guide("pointer_on")));
    *c = Some((Instant::now(), a.clone(), b.clone()));
    (a, b)
}

/// The Xbox (Guide) button. Only XInputGetStateEx reports it.
pub const GUIDE: u16 = 0x0400;

type GetStateEx = unsafe extern "system" fn(u32, *mut XINPUT_STATE) -> u32;

/// XInputGetStateEx: xinput1_4.dll's unnamed export 100 (XInputGetState plus the Guide button).
fn get_state_ex() -> Option<GetStateEx> {
    static F: OnceLock<Option<usize>> = OnceLock::new();
    let p = *F.get_or_init(|| unsafe {
        use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
        let name: Vec<u16> = "xinput1_4.dll\0".encode_utf16().collect();
        let m = LoadLibraryW(name.as_ptr());
        if m.is_null() {
            return None;
        }
        GetProcAddress(m, 100usize as *const u8).map(|f| f as usize)
    });
    p.map(|f| unsafe { std::mem::transmute::<usize, GetStateEx>(f) })
}

/// One controller's state, with the Guide button where Windows reports it.
pub fn state(i: u32) -> Option<XINPUT_STATE> {
    let mut s: XINPUT_STATE = unsafe { std::mem::zeroed() };
    let r = match get_state_ex() {
        Some(f) => unsafe { f(i, &mut s) },
        None => unsafe { XInputGetState(i, &mut s) },
    };
    (r == 0).then_some(s)
}

/// The controllers together: buttons from every connected one, each stick from
/// the pad where it is pushed furthest. With Steam Input on, a game sees Steam's virtual pad as
/// well as the real one, and only the real one reports the Xbox button, so
/// reading just the first could miss it.
pub fn pad() -> Option<XINPUT_STATE> {
    // An empty slot is slow to ask (some 60 us, against 1.5 for a controller),
    // and this runs 60 times a second during games: look for new ones once a second.
    static SLOTS: AtomicU32 = AtomicU32::new(0);
    static SCANNED: AtomicU64 = AtomicU64::new(0);
    let now = unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() };
    let full = now.saturating_sub(SCANNED.load(Ordering::Relaxed)) >= 1000;
    if full {
        SCANNED.store(now, Ordering::Relaxed);
    }
    let known = SLOTS.load(Ordering::Relaxed);
    let mut all = (0..4u32).filter(|i| full || known & (1 << i) != 0).filter_map(|i| {
        let s = state(i);
        if s.is_some() {
            SLOTS.fetch_or(1 << i, Ordering::Relaxed);
        } else {
            SLOTS.fetch_and(!(1 << i), Ordering::Relaxed);
        }
        s
    });
    let mut s = all.next()?;
    for o in all {
        let (g, h) = (&mut s.Gamepad, &o.Gamepad);
        g.wButtons |= h.wButtons;
        g.bLeftTrigger = g.bLeftTrigger.max(h.bLeftTrigger);
        g.bRightTrigger = g.bRightTrigger.max(h.bRightTrigger);
        let far = |a: i16, b: i16| if (b as i32).abs() > (a as i32).abs() { b } else { a };
        g.sThumbLX = far(g.sThumbLX, h.sThumbLX);
        g.sThumbLY = far(g.sThumbLY, h.sThumbLY);
        g.sThumbRX = far(g.sThumbRX, h.sThumbRX);
        g.sThumbRY = far(g.sThumbRY, h.sThumbRY);
    }
    Some(s)
}

fn axis(v: i16) -> f32 {
    let f = (v as f32 / 32767.0).clamp(-1.0, 1.0);
    if f.abs() < DEADZONE {
        0.0
    } else {
        // Rescale past the dead zone, then curve it for fine control near the centre.
        let t = (f.abs() - DEADZONE) / (1.0 - DEADZONE);
        f.signum() * t * t
    }
}

fn mouse(flags: u32, dx: i32, dy: i32, data: i32) {
    let i = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 { mi: MOUSEINPUT { dx, dy, mouseData: data as u32, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
    };
    unsafe { SendInput(1, &i, std::mem::size_of::<INPUT>() as i32) };
}

fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { 0 } | if matches!(vk, VK_LEFT | VK_UP | VK_RIGHT | VK_DOWN | VK_LWIN) { KEYEVENTF_EXTENDEDKEY } else { 0 }, time: 0, dwExtraInfo: 0 },
        },
    }
}

/// Press a key combination (modifiers first, released in reverse).
fn chord(keys: &[VIRTUAL_KEY]) {
    let mut v: Vec<INPUT> = keys.iter().map(|k| key(*k, false)).collect();
    v.extend(keys.iter().rev().map(|k| key(*k, true)));
    unsafe { SendInput(v.len() as u32, v.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
}


/// Press a combination given as raw virtual-key codes (the Game Bar's clip shortcuts).
pub(crate) fn send_chord(keys: &[u16]) {
    let v: Vec<VIRTUAL_KEY> = keys.iter().map(|k| *k as VIRTUAL_KEY).collect();
    chord(&v);
}

/// Name of the process whose window is in front, and whether it is us.
pub(crate) fn foreground() -> (String, bool) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_null() {
            return (String::new(), false);
        }
        let mut pid = 0;
        GetWindowThreadProcessId(fg, &mut pid);
        if pid == std::process::id() {
            return (String::new(), true);
        }
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return (String::new(), false);
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let name = if QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len) != 0 {
            let p = String::from_utf16_lossy(&buf[..len as usize]);
            p.rsplit('\\').next().unwrap_or("").to_ascii_lowercase()
        } else {
            String::new()
        };
        CloseHandle(h);
        (name, false)
    }
}

/// The window in front covers its whole screen (a game, or a video player in
/// full screen), the desktop itself excepted.
fn fullscreen_front() -> bool {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow, GetWindowRect};
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_null() {
            return false;
        }
        let mut class = [0u16; 64];
        let n = GetClassNameW(fg, class.as_mut_ptr(), class.len() as i32).max(0) as usize;
        let class = String::from_utf16_lossy(&class[..n]);
        if class == "Progman" || class == "WorkerW" {
            return false;
        }
        let mut r: RECT = std::mem::zeroed();
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetWindowRect(fg, &mut r) == 0 || GetMonitorInfoW(MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST), &mut mi) == 0 {
            return false;
        }
        let m = mi.rcMonitor;
        r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
    }
}

/// Start the thread. `running`: the game being played (0 = none).
pub fn start(running: Arc<AtomicU32>) {
    let _ = std::thread::Builder::new().name("remote".into()).spawn(move || {
        let mut prev = 0u16;
        let mut held_since: Option<Instant> = None;
        // The Xbox button pressed during a game, and when: released within a
        // second it opens the overlay, held a second it goes home.
        let mut guide_since: Option<Instant> = None;
        // View + RB is down (one screenshot per press).
        let mut shot_down = false;
        // Sub-pixel pointer and scroll remainders.
        let (mut rx, mut ry, mut rs, mut rh) = (0f32, 0f32, 0f32, 0f32);
        let mut last_fg = Instant::now() - Duration::from_secs(1);
        let (mut fg_name, mut fg_home) = (String::new(), true);
        let mut fg_full = false;
        // View or Menu tapped alone (not part of the View + Menu hold).
        let mut vm_mixed = false;
        // D-pad held as arrow keys: (button, since, last repeat).
        let mut arrow_held: Option<(u16, Instant, Instant)> = None;
        // Left button held down for A (released with A, or when leaving the browser).
        let mut left_down = false;
        // Keyboard navigation held: (direction, since, last repeat).
        let mut key_held: Option<((i32, i32), Instant, Instant)> = None;
        let mut hotkey_on = false;
        // The keyboard was up at the last look (its first look ignores held buttons).
        let mut was_typing = false;
        // Left and right trigger, held past halfway.
        let mut triggers = [false; 2];
        loop {
            if last_fg.elapsed() >= Duration::from_millis(250) {
                (fg_name, fg_home) = foreground();
                fg_full = !fg_home && fullscreen_front();
                last_fg = Instant::now();
                if !fg_home && !fg_name.is_empty() && running.load(Ordering::Relaxed) == 0 {
                    let mut e = EXPECT_UNTIL.lock().unwrap();
                    if let Some(t) = e.take() {
                        drop(e);
                        if Instant::now() < t {
                            adopt(&fg_name);
                        }
                    }
                }
            }
            // Ctrl+Shift+Tab opens the overlay, claimed only while a game is in front.
            let want_key = running.load(Ordering::Relaxed) != 0 && !fg_home && !fg_name.is_empty();
            if want_key != hotkey_on {
                hotkey_on = want_key;
                unsafe {
                    if want_key {
                        RegisterHotKey(std::ptr::null_mut(), 1, MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT, VK_TAB as u32);
                    } else {
                        UnregisterHotKey(std::ptr::null_mut(), 1);
                    }
                }
            }
            let mut msg: MSG = unsafe { std::mem::zeroed() };
            while unsafe { PeekMessageW(&mut msg, std::ptr::null_mut(), WM_HOTKEY, WM_HOTKEY, PM_REMOVE) } != 0 {
                let gw = GAME_WINDOW.load(Ordering::Relaxed);
                let minimized = gw != 0 && unsafe { IsWindow(gw as _) != 0 && IsIconic(gw as _) != 0 };
                if crate::vdesk::away_from_console() || minimized {
                    system::log("remote: Ctrl+Shift+Tab with the game out of view; back to the game");
                    request_resume();
                    system::manager("--home");
                } else {
                    save_game_window();
                    system::log(&format!("remote: Ctrl+Shift+Tab in a game ({fg_name}); overlay"));
                    request_overlay();
                }
            }
            // The built-in browser counts only while the home screen is in front.
            let embedded = EMBEDDED.load(Ordering::Relaxed) && fg_home;
            let typing = TYPING.load(Ordering::Relaxed) && fg_home;
            if typing && !was_typing {
                prev = 0xFFFF; // the A that opened the keyboard is not a key press
            }
            was_typing = typing;
            let app = !fg_home && !fg_name.is_empty() && APP_EXES.lock().unwrap().contains(&fg_name);
            // Anything else in front with no game running: the desktop, a launcher,
            // Settings... (not a full-screen window: an unknown game).
            let (p_off, p_on) = if fg_home || fg_name.is_empty() { (Vec::new(), Vec::new()) } else { pointer_lists() };
            let own = !fg_home && !fg_name.is_empty() && !pointer_for(&fg_name, &p_off, &p_on);
            let desktop = !fg_home && !fg_name.is_empty() && running.load(Ordering::Relaxed) == 0 && !app && !own && !BROWSERS.contains(&fg_name.as_str()) && (fg_name == "explorer.exe" || !fg_full);
            let browser = embedded || typing || app || desktop || BROWSERS.contains(&fg_name.as_str());
            if left_down && !browser {
                mouse(MOUSEEVENTF_LEFTUP, 0, 0, 0);
                left_down = false;
            }
            if fg_home && !embedded && !typing {
                // The home screen reads the controller itself (input.rs).
                prev = 0xFFFF; // nothing held now counts as a press later
                held_since = None;
                guide_since = None;
                std::thread::sleep(Duration::from_millis(250));
                continue;
            }
            // (Not while typing in the in-game menu: the keyboard needs it, below.)
            if running.load(Ordering::Relaxed) != 0 && !typing {
                // A game owns the controller. Only the Xbox button (a press: the
                // overlay; held a second: home), or View + Menu held for a
                // second (home), are ours; the game keeps running.
                let b = pad().map_or(0, |s| s.Gamepad.wButtons);
                let pressed = if prev == 0xFFFF { 0 } else { b & !prev };
                prev = b;
                if pressed & GUIDE != 0 {
                    // The game isn't in front (another desktop, or minimized): this
                    // press is "home", and whatever is in front isn't the game.
                    let gw = GAME_WINDOW.load(Ordering::Relaxed);
                    let minimized = gw != 0 && unsafe { IsWindow(gw as _) != 0 && IsIconic(gw as _) != 0 };
                    if crate::vdesk::away_from_console() || minimized {
                        system::log(&format!("remote: Xbox button with the game out of view ({fg_name}); back to the game"));
                        request_resume();
                        system::manager("--home");
                        prev = 0xFFFF;
                        std::thread::sleep(Duration::from_millis(50));
                        continue;
                    }
                    save_game_window();
                    // Opened on the press itself (no wait for the release); still
                    // held a second later, it is "home" and the overlay closes again.
                    system::log(&format!("remote: Xbox button in a game ({fg_name}); overlay"));
                    request_overlay();
                    guide_since = Some(Instant::now());
                }
                // View + RB: a screenshot, without opening the overlay (so the
                // game doesn't pause for it).
                let shot = b & (BACK | RB) == BACK | RB && b & START == 0;
                if shot && !shot_down {
                    save_game_window();
                    system::log(&format!("remote: View + RB in a game ({fg_name}); screenshot"));
                    request_screenshot();
                }
                shot_down = shot;
                if let Some(t) = guide_since {
                    if b & GUIDE == 0 {
                        guide_since = None;
                    } else if t.elapsed() >= RETURN_HOLD {
                        guide_since = None;
                        cancel_overlay();
                        system::log(&format!("remote: Xbox button held in a game ({fg_name}); home screen"));
                        system::manager("--home");
                        prev = 0xFFFF; // the rest of this hold doesn't count
                    }
                } else if b & (START | BACK) == START | BACK {
                    let t = *held_since.get_or_insert_with(Instant::now);
                    if t.elapsed() >= RETURN_HOLD {
                        save_game_window();
                        system::log(&format!("remote: View + Menu held in a game ({fg_name}); home screen"));
                        system::manager("--home");
                        held_since = Some(Instant::now() + Duration::from_secs(3600)); // once per hold
                    }
                } else {
                    held_since = None;
                }
                std::thread::sleep(Duration::from_millis(16));
                continue;
            }
            let Some(s) = pad() else {
                std::thread::sleep(Duration::from_millis(500));
                continue;
            };
            let b = s.Gamepad.wButtons;
            let pressed = if prev == 0xFFFF { 0 } else { b & !prev };
            let released = if prev == 0xFFFF { 0 } else { prev & !b };
            // (A light release, not just under halfway, so a trigger can't chatter.)
            let t = [s.Gamepad.bLeftTrigger, s.Gamepad.bRightTrigger];
            let down = [0, 1].map(|i| t[i] > 128 || (triggers[i] && t[i] > 64));
            let pulled = [0, 1].map(|i| prev != 0xFFFF && down[i] && !triggers[i]);
            triggers = down;
            prev = b;

            // The Xbox button: home, from any app or the desktop.
            if pressed & GUIDE != 0 {
                if typing && running.load(Ordering::Relaxed) != 0 {
                    osk::hide(); // in the in-game menu: just put the keyboard away
                } else if embedded {
                    send_cmd(BrowserCmd::Close);
                } else {
                    system::log(&format!("remote: Xbox button over {fg_name}; home screen"));
                    system::manager("--home");
                }
                prev = 0xFFFF;
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            // View + Menu held: back to the home screen.
            if !embedded && b & (START | BACK) == START | BACK {
                let t = *held_since.get_or_insert_with(Instant::now);
                if t.elapsed() >= RETURN_HOLD {
                    system::log(&format!("remote: View + Menu held over {fg_name}; back to the home screen"));
                    system::manager("--home");
                    held_since = None;
                    prev = 0xFFFF;
                }
            } else {
                held_since = None;
            }

            if !browser && osk::visible() {
                osk::hide();
            }
            if browser && osk::visible() {
                // The keyboard has the controller: D-pad / left stick move (with
                // repeat), A types, and Steam's shortcuts (see osk.rs).
                let g = &s.Gamepad;
                let (lx, ly) = (axis(g.sThumbLX), axis(g.sThumbLY));
                let dir = if b & 0x0001 != 0 || ly > 0.5 {
                    Some((0, -1))
                } else if b & 0x0002 != 0 || ly < -0.5 {
                    Some((0, 1))
                } else if b & 0x0004 != 0 || lx < -0.5 {
                    Some((-1, 0))
                } else if b & 0x0008 != 0 || lx > 0.5 {
                    Some((1, 0))
                } else {
                    None
                };
                match (dir, key_held) {
                    (Some(d), Some((h, since, last))) if h == d => {
                        if since.elapsed() >= Duration::from_millis(380) && last.elapsed() >= Duration::from_millis(90) {
                            osk::nav(d.0, d.1);
                            key_held = Some((d, since, Instant::now()));
                        }
                    }
                    (Some(d), _) => {
                        osk::nav(d.0, d.1);
                        key_held = Some((d, Instant::now(), Instant::now()));
                    }
                    (None, _) => key_held = None,
                }
                if pressed & A != 0 {
                    osk::press();
                }
                if pressed & B != 0 {
                    osk::hide();
                }
                if pressed & X != 0 {
                    osk::backspace();
                }
                if pressed & Y != 0 {
                    osk::space();
                }
                if pulled[0] {
                    osk::toggle_shift();
                }
                if pulled[1] {
                    osk::enter();
                }
                if pressed & LS != 0 {
                    osk::toggle_caps();
                }
                if pressed & LB != 0 {
                    osk::cursor_left();
                }
                if pressed & RB != 0 {
                    osk::cursor_right();
                }
            } else if browser && !typing {
                let g = &s.Gamepad;
                // Pointer: up to ~1400 px/s at full tilt (frame = 1/60 s).
                rx += axis(g.sThumbLX) * 24.0;
                ry -= axis(g.sThumbLY) * 24.0;
                let (dx, dy) = (rx.trunc() as i32, ry.trunc() as i32);
                if dx != 0 || dy != 0 {
                    mouse(MOUSEEVENTF_MOVE, dx, dy, 0);
                    rx -= dx as f32;
                    ry -= dy as f32;
                }
                // Scroll with the right stick (120 = one notch).
                rs += axis(g.sThumbRY) * 40.0;
                rh += axis(g.sThumbRX) * 40.0;
                if rs.abs() >= 1.0 {
                    mouse(MOUSEEVENTF_WHEEL, 0, 0, rs.trunc() as i32);
                    rs -= rs.trunc();
                }
                if rh.abs() >= 1.0 {
                    mouse(MOUSEEVENTF_HWHEEL, 0, 0, rh.trunc() as i32);
                    rh -= rh.trunc();
                }
                // A: the left button follows it, so dragging works.
                if pressed & A != 0 {
                    mouse(MOUSEEVENTF_LEFTDOWN, 0, 0, 0);
                    left_down = true;
                }
                if released & A != 0 && left_down {
                    mouse(MOUSEEVENTF_LEFTUP, 0, 0, 0);
                    left_down = false;
                }
                if embedded {
                    let b_cmd = if VIEWER.load(Ordering::Relaxed) { BrowserCmd::Close } else { BrowserCmd::Back };
                    for (bit, cmd) in [(B, b_cmd), (LB, BrowserCmd::Back), (RB, BrowserCmd::Forward), (BACK, BrowserCmd::Close), (START, BrowserCmd::Address)] {
                        if pressed & bit != 0 {
                            send_cmd(cmd);
                        }
                    }
                } else if pressed & B != 0 && (app || desktop) {
                    chord(&[VK_ESCAPE]);
                } else if pressed & B != 0 {
                    chord(&[VK_BROWSER_BACK]);
                }
                if pressed & X != 0 {
                    mouse(MOUSEEVENTF_RIGHTDOWN, 0, 0, 0);
                    mouse(MOUSEEVENTF_RIGHTUP, 0, 0, 0);
                }
                if pressed & Y != 0 {
                    osk::show();
                }
                if !embedded && pressed & RB != 0 {
                    chord(&[VK_CONTROL, VK_TAB]);
                }
                if !embedded && pressed & LB != 0 {
                    chord(&[VK_CONTROL, VK_SHIFT, VK_TAB]);
                }
                if !embedded {
                    // D-pad: arrow keys, repeating while held.
                    let pad_dir = [(0x0001u16, VK_UP), (0x0002, VK_DOWN), (0x0004, VK_LEFT), (0x0008, VK_RIGHT)].into_iter().find(|(bit, _)| b & bit != 0);
                    match (pad_dir, arrow_held) {
                        (Some((bit, vk)), Some((h, since, last))) if h == bit => {
                            if since.elapsed() >= Duration::from_millis(400) && last.elapsed() >= Duration::from_millis(80) {
                                chord(&[vk]);
                                arrow_held = Some((bit, since, Instant::now()));
                            }
                        }
                        (Some((bit, vk)), _) => {
                            chord(&[vk]);
                            arrow_held = Some((bit, Instant::now(), Instant::now()));
                        }
                        (None, _) => arrow_held = None,
                    }
                    // Menu tapped: Start menu; View tapped: Task View. Not when they
                    // were held together (that's "home").
                    if b & (START | BACK) == START | BACK {
                        vm_mixed = true;
                    }
                    if released & START != 0 && b & BACK == 0 && !vm_mixed {
                        chord(&[VK_LWIN]);
                    }
                    if released & BACK != 0 && b & START == 0 && !vm_mixed {
                        chord(&[VK_LWIN, VK_TAB]);
                    }
                    if b & (START | BACK) == 0 {
                        vm_mixed = false;
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(if browser { 16 } else { 100 }));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pointer_defaults_and_overrides() {
        let none: Vec<String> = Vec::new();
        assert!(pointer_for("notepad.exe", &none, &none), "plain apps get the pointer");
        assert!(!pointer_for("xboxpcapp.exe", &none, &none), "the Xbox app takes the controller itself");
        assert!(!pointer_for("foo.exe", &exe_list("Foo.exe; bar.exe"), &none), "owner's off list");
        assert!(pointer_for("xboxpcapp.exe", &none, &exe_list("XboxPcApp.exe")), "owner's on list wins");
        assert_eq!(exe_list(" A.exe ;; b.exe,"), vec!["a.exe", "b.exe"]);
    }
}
