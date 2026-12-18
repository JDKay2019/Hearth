//! Steam: locate, launch, find the Big Picture window, focus/minimize it.

use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{CloseHandle, BOOL, HANDLE, HWND, INVALID_HANDLE_VALUE, LPARAM};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows_sys::Win32::System::Threading::{
    AttachThreadInput, CreateProcessW, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW,
    PROCESS_INFORMATION, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    STARTUPINFOW,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYEVENTF_KEYUP, VK_MENU};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, BringWindowToTop, EnumWindows, GetAncestor, GetClassNameW,
    GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
    IsWindowVisible, SetForegroundWindow, ShowWindow, GA_ROOT, SW_MINIMIZE, SW_RESTORE, SW_SHOW,
    SW_SHOWNORMAL,
};

use crate::config::Config;
use crate::reg::Key;
use crate::util::{self, from_wide, wide};

pub fn steam_exe() -> Option<PathBuf> {
    if let Some(k) = Key::open(HKEY_CURRENT_USER, "Software\\Valve\\Steam", false) {
        if let Some(s) = k.get_string("SteamExe") {
            let p = PathBuf::from(s.replace('/', "\\"));
            if p.is_file() {
                return Some(p);
            }
        }
    }
    if let Some(k) = Key::open(HKEY_LOCAL_MACHINE, "SOFTWARE\\WOW6432Node\\Valve\\Steam", false) {
        if let Some(s) = k.get_string("InstallPath") {
            let p = PathBuf::from(s).join("steam.exe");
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

/// All (pid, exe name) pairs in a session.
fn processes(session: u32) -> Vec<(u32, String)> {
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
            if util::session_id_of(e.th32ProcessID) == Some(session) {
                out.push((e.th32ProcessID, from_wide(&e.szExeFile)));
            }
            ok = Process32NextW(snap, &mut e);
        }
        CloseHandle(snap);
    }
    out
}

pub fn find_pids(session: u32, exe: &str) -> Vec<u32> {
    processes(session)
        .into_iter()
        .filter(|(_, n)| n.eq_ignore_ascii_case(exe))
        .map(|(p, _)| p)
        .collect()
}

pub fn find_steam_pid(session: u32) -> Option<u32> {
    find_pids(session, "steam.exe").into_iter().next()
}

pub fn open_for_wait(pid: u32) -> Option<HANDLE> {
    let h = unsafe { OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    (!h.is_null()).then_some(h)
}

/// Start `steam.exe -gamepadui`. Returns (process handle, pid).
pub fn launch_gamepadui(exe: &Path) -> Option<(HANDLE, u32)> {
    launch_with(exe, "-gamepadui")
}

/// Start Steam without opening any window of its own (home screen mode).
pub fn launch_silent(exe: &Path) -> Option<(HANDLE, u32)> {
    launch_with(exe, "-silent")
}

/// Start a program; returns (process handle, pid).
pub fn launch_with(exe: &Path, args: &str) -> Option<(HANDLE, u32)> {
    let mut cmd = wide(&format!("\"{}\" {}", exe.display(), args));
    let dir = exe.parent().map(|d| util::wide_os(d.as_os_str()));
    unsafe {
        let mut si: STARTUPINFOW = std::mem::zeroed();
        si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
        let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
        let ok = CreateProcessW(
            null(),
            cmd.as_mut_ptr(),
            null(),
            null(),
            0,
            0,
            null(),
            dir.as_ref().map_or(null(), |d| d.as_ptr()),
            &si,
            &mut pi,
        );
        if ok == 0 {
            crate::log!("steam: CreateProcess failed ({})", std::io::Error::last_os_error());
            return None;
        }
        CloseHandle(pi.hThread);
        crate::log!("launched {} {args}, pid {}", exe.display(), pi.dwProcessId);
        Some((pi.hProcess, pi.dwProcessId))
    }
}

/// Ask the running Steam to open Big Picture. Passing the URL straight to
/// steam.exe (which forwards it to the running instance) skips the shell's
/// protocol lookup, which took over a second via ShellExecute.
pub fn open_bigpicture_with(exe: Option<&Path>) {
    if let Some(exe) = exe {
        let mut cmd = wide(&format!("\"{}\" steam://open/bigpicture", exe.display()));
        let dir = exe.parent().map(|d| util::wide_os(d.as_os_str()));
        unsafe {
            let mut si: STARTUPINFOW = std::mem::zeroed();
            si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
            let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
            if CreateProcessW(
                null(),
                cmd.as_mut_ptr(),
                null(),
                null(),
                0,
                0,
                null(),
                dir.as_ref().map_or(null(), |d| d.as_ptr()),
                &si,
                &mut pi,
            ) != 0
            {
                CloseHandle(pi.hThread);
                CloseHandle(pi.hProcess);
                crate::log!("steam: asked Steam to open Big Picture");
                return;
            }
        }
    }
    open_bigpicture();
}

pub fn open_bigpicture() {
    let verb = wide("open");
    let url = wide("steam://open/bigpicture");
    unsafe {
        ShellExecuteW(null_mut(), verb.as_ptr(), url.as_ptr(), null(), null(), SW_SHOWNORMAL);
    }
    crate::log!("steam: opened steam://open/bigpicture");
}

pub fn window_title(h: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32) };
    from_wide(&buf[..n.max(0) as usize])
}

pub fn window_class(h: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetClassNameW(h, buf.as_mut_ptr(), buf.len() as i32) };
    from_wide(&buf[..n.max(0) as usize])
}

pub fn window_pid(h: HWND) -> u32 {
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(h, &mut pid);
    }
    pid
}

pub fn process_name(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len);
        CloseHandle(h);
        if ok == 0 {
            return None;
        }
        let full = from_wide(&buf[..len as usize]);
        Some(full.rsplit('\\').next().unwrap_or(&full).to_string())
    }
}

/// Is `h` Steam's Big Picture window? Title/class first (cheap), then owner process.
pub fn is_bp_window(h: HWND, cfg: &Config) -> bool {
    if h.is_null() || unsafe { GetAncestor(h, GA_ROOT) } != h {
        return false;
    }
    let title_ok = !cfg.bp_title.is_empty() && window_title(h).eq_ignore_ascii_case(&cfg.bp_title);
    let class_ok = !cfg.bp_class.is_empty() && window_class(h).eq_ignore_ascii_case(&cfg.bp_class);
    let matched = match (cfg.bp_title.is_empty(), cfg.bp_class.is_empty()) {
        // Both configured: require both.
        (false, false) => title_ok && class_ok,
        _ => title_ok || class_ok,
    };
    if !matched {
        return false;
    }
    matches!(
        process_name(window_pid(h)).map(|n| n.to_ascii_lowercase()).as_deref(),
        Some("steam.exe") | Some("steamwebhelper.exe")
    )
}

struct FindCtx<'a> {
    cfg: &'a Config,
    found: HWND,
}

unsafe extern "system" fn find_cb(h: HWND, lp: LPARAM) -> BOOL {
    let ctx = &mut *(lp as *mut FindCtx);
    if IsWindowVisible(h) != 0 && is_bp_window(h, ctx.cfg) {
        ctx.found = h;
        return 0;
    }
    1
}

/// The visible Big Picture window, if any.
pub fn find_bp_window(cfg: &Config) -> Option<HWND> {
    let mut ctx = FindCtx { cfg, found: null_mut() };
    unsafe {
        EnumWindows(Some(find_cb), &mut ctx as *mut _ as LPARAM);
    }
    (!ctx.found.is_null()).then_some(ctx.found)
}

/// Restore and bring to the foreground, working around focus-stealing rules.
pub fn focus(h: HWND) {
    unsafe {
        if IsIconic(h) != 0 {
            ShowWindow(h, SW_RESTORE);
        } else {
            ShowWindow(h, SW_SHOW);
        }
        AllowSetForegroundWindow(window_pid(h));
        let fg = GetForegroundWindow();
        let me = GetCurrentThreadId();
        let fg_tid = if fg.is_null() { 0 } else { GetWindowThreadProcessId(fg, null_mut()) };
        let attached = fg_tid != 0 && fg_tid != me && AttachThreadInput(me, fg_tid, 1) != 0;
        BringWindowToTop(h);
        SetForegroundWindow(h);
        if attached {
            AttachThreadInput(me, fg_tid, 0);
        }
        if GetForegroundWindow() != h {
            // Last resort: a synthetic Alt tap lifts the foreground lock.
            keybd_event(VK_MENU as u8, 0, 0, 0);
            keybd_event(VK_MENU as u8, 0, KEYEVENTF_KEYUP, 0);
            SetForegroundWindow(h);
        }
    }
}

pub fn minimize(h: HWND) {
    unsafe {
        ShowWindow(h, SW_MINIMIZE);
    }
}

/// True if an ordinary app window (not the desktop or taskbar, not `except`)
/// is in the foreground, e.g. a game running in front of Big Picture,
/// fullscreen or windowed.
pub fn foreground_is_app(except: HWND) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_null() || fg == except || IsWindowVisible(fg) == 0 {
            return false;
        }
        let class = window_class(fg);
        !matches!(
            class.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Hearth.Cover" | "Hearth.Session"
        )
    }
}

unsafe extern "system" fn probe_cb(h: HWND, _: LPARAM) -> BOOL {
    let pid = window_pid(h);
    if let Some(name) = process_name(pid) {
        let n = name.to_ascii_lowercase();
        if n == "steam.exe" || n == "steamwebhelper.exe" {
            let title = window_title(h);
            if !title.is_empty() || IsWindowVisible(h) != 0 {
                crate::log!(
                    "probe: hwnd={:?} pid={} exe={} visible={} iconic={} class={:?} title={:?}",
                    h,
                    pid,
                    name,
                    IsWindowVisible(h) != 0,
                    IsIconic(h) != 0,
                    window_class(h),
                    title
                );
            }
        }
    }
    1
}

/// `--probe`: log every titled/visible top-level window owned by Steam, so the
/// Big Picture window's real title/class can be checked on this machine.
pub fn probe(cfg: &Config) {
    crate::log!("probe: looking for Big Picture title={:?} class={:?}", cfg.bp_title, cfg.bp_class);
    unsafe {
        EnumWindows(Some(probe_cb), 0);
    }
    match find_bp_window(cfg) {
        Some(h) => crate::log!("probe: MATCH hwnd={h:?} class={:?} title={:?}", window_class(h), window_title(h)),
        None => crate::log!("probe: no visible window matches the configured title/class"),
    }
}

// ----- Hearth home screen -----

pub const HOME_EXE: &str = "hearth-home.exe";
pub const HOME_TITLE: &str = "Hearth Home";

/// A top-level window titled "Hearth Home" owned by hearth-home.exe.
pub fn is_home_window(h: HWND) -> bool {
    !h.is_null()
        && unsafe { GetAncestor(h, GA_ROOT) } == h
        && window_title(h) == HOME_TITLE
        && process_name(window_pid(h)).is_some_and(|n| n.eq_ignore_ascii_case(HOME_EXE))
}

unsafe extern "system" fn find_home_cb(h: HWND, lp: LPARAM) -> BOOL {
    let found = &mut *(lp as *mut HWND);
    if IsWindowVisible(h) != 0 && is_home_window(h) {
        *found = h;
        return 0;
    }
    1
}

/// The home screen's window, if it is up.
pub fn find_home_window() -> Option<HWND> {
    let mut found: HWND = null_mut();
    unsafe {
        EnumWindows(Some(find_home_cb), &mut found as *mut _ as LPARAM);
    }
    (!found.is_null()).then_some(found)
}

/// Is the foreground window a game launcher's own window (Steam, GOG Galaxy, ...)?
pub fn foreground_is_launcher() -> bool {
    const LAUNCHERS: &[&str] = &[
        "steam.exe",
        "steamwebhelper.exe",
        "galaxyclient.exe",
        "epicgameslauncher.exe",
        "eadesktop.exe",
        "upc.exe",
        "ubisoftconnect.exe",
        "battle.net.exe",
        "xboxpcapp.exe",
        "xboxpcappce.exe",
    ];
    let fg = unsafe { GetForegroundWindow() };
    !fg.is_null() && process_name(window_pid(fg)).is_some_and(|n| LAUNCHERS.contains(&n.to_ascii_lowercase().as_str()))
}

/// The Steam game running now (0 = none), from Steam's RunningAppID.
pub fn running_app_id() -> u32 {
    match Key::open(HKEY_CURRENT_USER, "Software\\Valve\\Steam", false).and_then(|k| k.get("RunningAppID")) {
        Some(crate::reg::Value::Dword(v)) => v,
        _ => 0,
    }
}

/// Ask Steam to close Big Picture (Steam keeps running).
pub fn close_bigpicture() {
    let url = wide("steam://close/bigpicture");
    let verb = wide("open");
    unsafe {
        ShellExecuteW(null_mut(), verb.as_ptr(), url.as_ptr(), null(), null(), 0);
    }
    crate::log!("steam: asked Steam to close Big Picture");
}
