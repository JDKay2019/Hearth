//! Actions outside the UI: Steam, the Hearth manager, power.

use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use eframe::egui;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegGetValueW, RegNotifyChangeKeyValue, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_NOTIFY,
    KEY_READ, REG_NOTIFY_CHANGE_LAST_SET, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn steam_exe() -> Option<PathBuf> {
    let key = w("Software\\Valve\\Steam");
    let val = w("SteamExe");
    let mut buf = [0u16; 520];
    let mut len = (buf.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), val.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut _, &mut len)
    };
    if r != 0 {
        return None;
    }
    let n = buf.iter().position(|&c| c == 0).unwrap_or(0);
    Some(PathBuf::from(String::from_utf16_lossy(&buf[..n]).replace('/', "\\"))).filter(|p| p.is_file())
}

/// Pass a steam:// URL to Steam (starts it if needed).
fn steam_url(url: &str) -> bool {
    match steam_exe() {
        Some(exe) => Command::new(exe).arg(url).spawn().is_ok(),
        None => false,
    }
}

pub fn launch_game(appid: u32) -> bool {
    steam_url(&format!("steam://rungameid/{appid}"))
}

/// A steam:// address (a non-Steam game added to Steam).
pub fn launch_steam_url(url: &str) -> bool {
    steam_url(url)
}

/// Through the manager when it runs (so it brings the home screen back after),
/// otherwise straight to Steam.
pub fn open_big_picture() -> bool {
    if manager("--bigpicture") {
        return true;
    }
    steam_url("steam://open/bigpicture")
}

/// Run `hearth.exe <arg>` from the same folder (forwards to the manager).
/// Set in --windowed / --dry-run test runs: never talk to the real Hearth.
pub static TEST_MODE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn manager(arg: &str) -> bool {
    if TEST_MODE.load(Ordering::Relaxed) {
        return false;
    }
    if portable() {
        return portable_command(arg);
    }
    match manager_exe() {

        Some(exe) => Command::new(exe).arg(arg).spawn().is_ok(),
        None => false,
    }
}

/// The session manager beside this exe (not this exe itself).
fn manager_exe() -> Option<PathBuf> {
    let me = std::env::current_exe().ok()?;
    let exe = me.parent()?.join("hearth.exe");
    (exe.is_file() && !exe.to_string_lossy().eq_ignore_ascii_case(&me.to_string_lossy())).then_some(exe)
}

/// The portable version: the home screen on its own, without the session
/// manager (no installer, nothing set up at sign-in). Also `--portable`.
pub fn portable() -> bool {
    static P: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *P.get_or_init(|| std::env::args().any(|a| a == "--portable") || manager_exe().is_none())
}

/// What the manager would do, done by the home screen itself: "--home" brings
/// its window back, "--desktop" minimises it.
fn portable_command(arg: &str) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic, ShowWindow, SW_MINIMIZE, SW_RESTORE};
    let Some(h) = crate::vdesk::own_window() else { return false };
    let h = h.0 as windows_sys::Win32::Foundation::HWND;
    match arg {
        "--home" => {
            unsafe {
                if IsIconic(h) != 0 {
                    ShowWindow(h, SW_RESTORE);
                }
            }
            crate::shell::bring_to_front(h as usize);
            true
        }
        "--desktop" => {
            unsafe { ShowWindow(h, SW_MINIMIZE) };
            true
        }
        _ => false,
    }
}

/// Power calls are refused in a test or dry run, whoever asks.
fn power_refused(what: &str) -> bool {
    let refused = TEST_MODE.load(Ordering::Relaxed);
    if refused {
        log(&format!("power: {what} refused in a test run"));
    }
    refused
}

pub fn sleep() {
    if power_refused("sleep") {
        return;
    }
    unsafe {
        windows_sys::Win32::System::Power::SetSuspendState(0, 0, 0);
    }
}

/// Hibernate (needs hibernation turned on: see `hibernate_enabled`).
pub fn hibernate() {
    if power_refused("hibernate") {
        return;
    }
    unsafe {
        windows_sys::Win32::System::Power::SetSuspendState(1, 0, 0);
    }
}

/// Is hibernation turned on in Windows (`powercfg /hibernate on`)?
pub fn hibernate_enabled() -> bool {
    let key = w("SYSTEM\\CurrentControlSet\\Control\\Power");
    let val = w("HibernateEnabled");
    let mut v = 0u32;
    let mut len = 4u32;
    let r = unsafe {
        RegGetValueW(windows_sys::Win32::System::Registry::HKEY_LOCAL_MACHINE, key.as_ptr(), val.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), &mut v as *mut _ as *mut _, &mut len)
    };
    r == 0 && v != 0
}

/// Is a Windows service of this name installed?
pub fn service_installed(name: &str) -> bool {
    use windows_sys::Win32::System::Registry::{RegCloseKey, RegOpenKeyExW, KEY_READ};
    let key = w(&format!("SYSTEM\\CurrentControlSet\\Services\\{name}"));
    let mut h = std::ptr::null_mut();
    let r = unsafe { RegOpenKeyExW(windows_sys::Win32::System::Registry::HKEY_LOCAL_MACHINE, key.as_ptr(), 0, KEY_READ, &mut h) };
    if r == 0 {
        unsafe { RegCloseKey(h) };
    }
    r == 0
}

pub fn restart() {
    if power_refused("restart") {
        return;
    }
    let _ = Command::new("shutdown.exe").args(["/r", "/t", "0"]).creation_flags(CREATE_NO_WINDOW).spawn();
}

pub fn shut_down() {
    if power_refused("shut down") {
        return;
    }
    let _ = Command::new("shutdown.exe").args(["/s", "/t", "0"]).creation_flags(CREATE_NO_WINDOW).spawn();
}

fn running_appid() -> u32 {
    let key = w("Software\\Valve\\Steam");
    let val = w("RunningAppID");
    let mut v = 0u32;
    let mut len = 4u32;
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), val.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), &mut v as *mut _ as *mut _, &mut len);
    }
    v
}

/// Watch Steam's `RunningAppID` (event-driven: RegNotifyChangeKeyValue blocks
/// until the key changes). When a game ends, ask the manager to bring the home
/// screen back to the front.
pub fn watch_running_game(ctx: &egui::Context) -> Arc<AtomicU32> {
    let current = Arc::new(AtomicU32::new(running_appid()));
    let (cur, ctx) = (current.clone(), ctx.clone());
    std::thread::Builder::new()
        .name("steam-watch".into())
        .spawn(move || unsafe {
            let path = w("Software\\Valve\\Steam");
            let mut key: HKEY = std::ptr::null_mut();
            if RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, KEY_READ | KEY_NOTIFY, &mut key) != 0 {
                return;
            }
            loop {
                if RegNotifyChangeKeyValue(key, 0, REG_NOTIFY_CHANGE_LAST_SET, std::ptr::null_mut(), 0) != 0 {
                    break;
                }
                let now = running_appid();
                let before = cur.swap(now, Ordering::Relaxed);
                if before != now {
                    if before != 0 && now == 0 {
                        manager("--game-ended"); // home screen back in front (Game Mode only)
                    }
                    ctx.request_repaint();
                }
            }
            RegCloseKey(key);
        })
        .expect("steam watch thread");
    current
}

/// Local time as (hour, minute).
pub fn clock() -> (u16, u16) {
    unsafe {
        let mut st = std::mem::zeroed();
        windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut st);
        let st: windows_sys::Win32::Foundation::SYSTEMTIME = st;
        (st.wHour, st.wMinute)
    }
}

pub fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// A game is being played and the home screen is behind it: background checks
/// pause and what can be rebuilt is let go (App::rest_tick).
pub static RESTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Hand unused memory back to Windows (it pages in again as it is touched).
pub fn trim_memory() {
    use windows_sys::Win32::System::Memory::SetProcessWorkingSetSizeEx;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    unsafe { SetProcessWorkingSetSizeEx(GetCurrentProcess(), usize::MAX, usize::MAX, 0) };
}

/// When the process started (set first thing in main).
pub static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

/// One line to %LOCALAPPDATA%\Hearth\home.log (startup timings, errors).
/// Kept small: started afresh once it passes 256 KB.
pub fn log(msg: &str) {
    use std::io::Write;
    let Some(dir) = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Hearth")) else { return };
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("home.log");
    let fresh = std::fs::metadata(&path).is_ok_and(|m| m.len() > 256 * 1024);
    let mut o = std::fs::OpenOptions::new();
    o.create(true);
    if fresh { o.write(true).truncate(true) } else { o.append(true) };
    if let Ok(mut f) = o.open(&path) {
        let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        let since = START.get().map(|s| s.elapsed().as_millis()).unwrap_or(0);
        let _ = writeln!(f, "{ms} [{}] +{since} ms {msg}", std::process::id());
    }
}

/// Full paths of running processes (those we may query).
pub fn process_paths() -> Vec<String> {
    processes().into_iter().map(|(_, p)| p).collect()
}

/// Running processes (those we may query): id and full path.
fn processes() -> Vec<(u32, String)> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    let mut out = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return out;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e);
        while ok != 0 {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, e.th32ProcessID);
            if !h.is_null() {
                let mut buf = [0u16; 1024];
                let mut len = buf.len() as u32;
                if QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len) != 0 {
                    out.push((e.th32ProcessID, String::from_utf16_lossy(&buf[..len as usize])));
                }
                CloseHandle(h);
            }
            ok = Process32NextW(snap, &mut e);
        }
        CloseHandle(snap);
    }
    out
}

/// Is a process with this exe name running?
pub fn process_running(exe_name: &str) -> bool {
    process_paths().iter().any(|p| p.rsplit('\\').next().is_some_and(|n| n.eq_ignore_ascii_case(exe_name)))
}

/// A non-Steam game was started: watch its install folder for a running
/// process (checking every 2 s; a launcher may take a while to start it),
/// mark it as playing, and when none has run for 15 s, treat the game as
/// ended and bring the home screen back. Steam games use RunningAppID instead.
pub fn watch_folder_game(dir: PathBuf, key: u32, running: Arc<AtomicU32>, ctx: egui::Context) {
    let prefix = dir.to_string_lossy().to_lowercase().trim_end_matches('\\').to_string() + "\\";
    let _ = std::thread::Builder::new().name("game-watch".into()).spawn(move || {
        let in_dir = || processes().into_iter().find(|(_, p)| p.to_lowercase().starts_with(&prefix)).map(|(id, _)| id);
        let start = std::time::Instant::now();
        // Wait up to 3 minutes for it to appear.
        loop {
            if in_dir().is_some() {
                break;
            }
            if start.elapsed() > std::time::Duration::from_secs(180) {
                log(&format!("game-watch: nothing started in {}", dir.display()));
                return;
            }
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
        log(&format!("game-watch: running from {}", dir.display()));
        running.store(key, Ordering::Relaxed);
        ctx.request_repaint();
        let mut gone_since: Option<std::time::Instant> = None;
        loop {
            if let Some(pid) = in_dir() {
                gone_since = None;
                // Sleep until it ends; no looking through every process meanwhile.
                if !wait_for_exit(pid) {
                    std::thread::sleep(std::time::Duration::from_secs(2));
                }
                continue;
            }
            std::thread::sleep(std::time::Duration::from_secs(2));
            let since = *gone_since.get_or_insert_with(std::time::Instant::now);
            if since.elapsed() >= std::time::Duration::from_secs(15) {
                break;
            }
        }
        log("game-watch: game ended");
        let _ = running.compare_exchange(key, 0, Ordering::Relaxed, Ordering::Relaxed);
        manager("--game-ended");
        ctx.request_repaint();
    });
}

/// Block until the process ends. False if it may not be waited on.
fn wait_for_exit(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject, INFINITE};
    const SYNCHRONIZE: u32 = 0x0010_0000;
    unsafe {
        let h = OpenProcess(SYNCHRONIZE, 0, pid);
        if h.is_null() {
            return false;
        }
        let r = WaitForSingleObject(h, INFINITE);
        CloseHandle(h);
        r == WAIT_OBJECT_0
    }
}

/// Open the chosen web browser full screen (browser.rs).
pub fn open_browser() -> bool {
    crate::browser::open()
}

/// Process ids that have a visible, un-owned top-level window.
fn pids_with_windows() -> Vec<u32> {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindow, GetWindowThreadProcessId, IsWindowVisible, GW_OWNER};
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> i32 {
        let out = &mut *(l as *mut Vec<u32>);
        if IsWindowVisible(h) != 0 && GetWindow(h, GW_OWNER).is_null() {
            let mut pid = 0;
            GetWindowThreadProcessId(h, &mut pid);
            out.push(pid);
        }
        1
    }
    let mut v: Vec<u32> = Vec::new();
    unsafe { EnumWindows(Some(each), &mut v as *mut _ as LPARAM) };
    v
}

fn pids_named(exe_name: &str) -> Vec<u32> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };
    let mut out = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return out;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e);
        while ok != 0 {
            let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(0);
            if String::from_utf16_lossy(&e.szExeFile[..n]).eq_ignore_ascii_case(exe_name) {
                out.push(e.th32ProcessID);
            }
            ok = Process32NextW(snap, &mut e);
        }
        CloseHandle(snap);
    }
    out
}


/// Windows power mode (Settings > System > Power > Power mode), as the
/// overlay scheme Windows uses for it: 0 best power efficiency, 1 balanced,
/// 2 best performance.
const POWER_MODES: [u128; 3] = [
    0x961cc777_2547_4f9d_8174_7d86181b8a7a,
    0,
    0xded574b5_45a0_4f42_8737_46345c09c238,
];

fn guid_from(v: u128) -> windows_sys::core::GUID {
    windows_sys::core::GUID::from_u128(v)
}

fn powrprof(name: &[u8]) -> Option<*const core::ffi::c_void> {
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    let lib = unsafe { LoadLibraryW(w("powrprof.dll").as_ptr()) };
    if lib.is_null() {
        return None;
    }
    unsafe { GetProcAddress(lib, name.as_ptr()) }.map(|f| f as *const core::ffi::c_void)
}

pub fn power_mode() -> Option<usize> {
    let f = powrprof(b"PowerGetEffectiveOverlayScheme\0")?;
    let f: unsafe extern "system" fn(*mut windows_sys::core::GUID) -> u32 = unsafe { std::mem::transmute(f) };
    let mut g = guid_from(0);
    if unsafe { f(&mut g) } != 0 {
        return None;
    }
    let v = ((g.data1 as u128) << 96) | ((g.data2 as u128) << 80) | ((g.data3 as u128) << 64) | u64::from_be_bytes(g.data4) as u128;
    POWER_MODES.iter().position(|m| *m == v).or(Some(1))
}

pub fn set_power_mode(i: usize) -> bool {
    let Some(f) = powrprof(b"PowerSetActiveOverlayScheme\0") else { return false };
    let f: unsafe extern "system" fn(*const windows_sys::core::GUID) -> u32 = unsafe { std::mem::transmute(f) };
    let g = guid_from(POWER_MODES[i.min(2)]);
    unsafe { f(&g) == 0 }
}

/// After opening an app from the home screen (browser, a launcher, the Xbox
/// app): once it has been in front and then closed for 3 s, bring the home
/// screen back. `by_window`: watch for its visible windows (it may hand off to
/// a copy already running); otherwise watch for its process (Store apps,
/// whose windows belong to ApplicationFrameHost). Also comes back if the bare
/// desktop is left in front. `maximize`: fill the screen with the app's window
/// when it first comes forward (launchers open as normal windows).
/// whose windows belong to ApplicationFrameHost). Ends if the home screen
/// comes back some other way (remote.rs: View + Menu held). Twice a second.
pub fn watch_opened_app(exe_names: Vec<String>, by_window: bool, maximize: bool) {
    let _ = std::thread::Builder::new().name("app-watch".into()).spawn(move || {
        let present = || {
            let pids: Vec<u32> = exe_names.iter().flat_map(|n| pids_named(n)).collect();
            if by_window {
                pids_with_windows().iter().any(|p| pids.contains(p))
            } else {
                !pids.is_empty()
            }
        };
        let start = std::time::Instant::now();
        let mut seen = false;
        // The home screen is still in front for a moment after opening the
        // app: only its coming back *after* something else was in front counts.
        let mut left_home = false;
        let mut gone_since: Option<std::time::Instant> = None;
        let mut desktop_since: Option<std::time::Instant> = None;
        loop {
            std::thread::sleep(std::time::Duration::from_millis(500));
            let home = home_in_front();
            if !home {
                if !left_home && maximize {
                    maximize_foreground();
                }
                left_home = true;
            } else if left_home {
                return;
            }
            if left_home && desktop_in_front() {
                let t = *desktop_since.get_or_insert_with(std::time::Instant::now);
                if t.elapsed() >= std::time::Duration::from_secs(2) {
                    log(&format!("app-watch: desktop in front after {}; back to the home screen", exe_names.join("/")));
                    manager("--home");
                    return;
                }
            } else {
                desktop_since = None;
            }
            if present() {
                seen = true;
                gone_since = None;
            } else if seen {
                let t = *gone_since.get_or_insert_with(std::time::Instant::now);
                if t.elapsed() >= std::time::Duration::from_secs(3) {
                    log(&format!("app-watch: {} closed; back to the home screen", exe_names.join("/")));
                    manager("--home");
                    return;
                }
            } else if start.elapsed() > std::time::Duration::from_secs(60) {
                log(&format!("app-watch: {} never appeared", exe_names.join("/")));
                return;
            }
        }
    });
}

/// Nothing but the desktop (or the hidden taskbar) is in front.
fn desktop_in_front() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow};
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_null() {
        return true;
    }
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(fg, buf.as_mut_ptr(), buf.len() as i32) };
    let class = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
    matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
}

/// Maximize the window in front if it is a normal, resizable one.
fn maximize_foreground() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowLongW, IsZoomed, ShowWindow, GWL_STYLE, SW_MAXIMIZE, WS_MAXIMIZEBOX,
    };
    unsafe {
        let fg = GetForegroundWindow();
        if !fg.is_null() && IsZoomed(fg) == 0 && (GetWindowLongW(fg, GWL_STYLE) as u32) & WS_MAXIMIZEBOX != 0 {
            ShowWindow(fg, SW_MAXIMIZE);
        }
    }
}

/// Is the home screen (this process) in front?
pub fn home_in_front() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let fg = unsafe { GetForegroundWindow() };
    let mut pid = 0;
    if !fg.is_null() {
        unsafe { GetWindowThreadProcessId(fg, &mut pid) };
    }
    pid == std::process::id()
}

/// The window in front, if it belongs to a process with this exe name.
pub fn foreground_of(exe_name: &str) -> Option<usize> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_null() {
        return None;
    }
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(fg, &mut pid) };
    pids_named(exe_name).contains(&pid).then_some(fg as usize)
}

/// Does this window cover its whole monitor (full screen)?
pub fn covers_monitor(h: usize) -> bool {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;
    unsafe {
        let hwnd = h as windows_sys::Win32::Foundation::HWND;
        let mut r: RECT = std::mem::zeroed();
        GetWindowRect(hwnd, &mut r);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi);
        let m = mi.rcMonitor;
        r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
    }
}

/// Press and release one key (goes to the window in front).
pub fn press_key(vk: windows_sys::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP};
    let mk = |up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { 0 }, time: 0, dwExtraInfo: 0 } },
    };
    let v = [mk(false), mk(true)];
    unsafe { SendInput(2, v.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
}

/// Put the mouse pointer in the middle of the main screen.
pub fn pointer_to_centre() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SetCursorPos, SM_CXSCREEN, SM_CYSCREEN};
    unsafe { SetCursorPos(GetSystemMetrics(SM_CXSCREEN) / 2, GetSystemMetrics(SM_CYSCREEN) / 2) };
}

/// The battery's charge and whether it's charging; None on a PC without one.
pub fn battery() -> Option<(u8, bool)> {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut s: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    if unsafe { GetSystemPowerStatus(&mut s) } == 0 || s.BatteryFlag & 128 != 0 || s.BatteryFlag == 255 || s.BatteryLifePercent > 100 {
        return None;
    }
    Some((s.BatteryLifePercent, s.ACLineStatus == 1))
}

/// Ask the session manager to restart Steam, hidden (it then reads games
/// SteamCMD installed). False without the manager (portable, test runs).
pub fn restart_steam() -> bool {
    manager_exe().is_some() && manager("--restart-steam")
}
