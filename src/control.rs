//! Talking to running instances: forward commands, `--restore`, `--stop-all`.

use std::ptr::null;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, HWND, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::RemoteDesktop::{WTSEnumerateSessionsW, WTSFreeMemory, WTS_SESSION_INFOW};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcessId, OpenEventW, OpenMutexW, OpenProcess, SetEvent, TerminateProcess,
    WaitForSingleObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, SendMessageTimeoutW, SMTO_ABORTIFHUNG, WM_COPYDATA,
};

use crate::taskbar;
use crate::util::{self, from_wide, wide};

pub const COPYDATA_MAGIC: usize = 0x434D_0001;
const SYNCHRONIZE: u32 = 0x0010_0000;
const EVENT_MODIFY_STATE: u32 = 0x0002;
const PROCESS_TERMINATE: u32 = 0x0001;

pub fn find_instance() -> HWND {
    let c = wide(util::WINDOW_CLASS);
    unsafe { FindWindowW(c.as_ptr(), null()) }
}

/// Send a command ("gamemode", "desktop", "toggle", "quit") to the instance in
/// this session. False if there is none.
pub fn send(cmd: &str) -> bool {
    let h = find_instance();
    if h.is_null() {
        return false;
    }
    let bytes = cmd.as_bytes();
    let cds = COPYDATASTRUCT {
        dwData: COPYDATA_MAGIC,
        cbData: bytes.len() as u32,
        lpData: bytes.as_ptr() as *mut _,
    };
    let mut result = 0usize;
    let r = unsafe {
        SendMessageTimeoutW(
            h,
            WM_COPYDATA,
            0,
            &cds as *const _ as isize,
            SMTO_ABORTIFHUNG,
            3000,
            &mut result,
        )
    };
    r != 0
}

fn mutex_exists(session: u32) -> bool {
    let n = wide(&util::mutex_name(session));
    let h = unsafe { OpenMutexW(SYNCHRONIZE, 0, n.as_ptr()) };
    if h.is_null() {
        // ERROR_ACCESS_DENIED would mean it exists; we create it with a DACL
        // that admits Administrators, so treat only "not found" as gone.
        return unsafe { windows_sys::Win32::Foundation::GetLastError() } == 5;
    }
    unsafe { CloseHandle(h) };
    true
}

fn wait_gone(sessions: &[u32], timeout: Duration) -> bool {
    let start = Instant::now();
    loop {
        if sessions.iter().all(|s| !mutex_exists(*s)) {
            return true;
        }
        if start.elapsed() >= timeout {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// `--restore`: stop the instance in this session (it shows the taskbar on the
/// way out), then show the taskbar regardless. Works with no instance running.
pub fn restore() -> i32 {
    let sid = util::session_id();
    if send("quit") {
        crate::log!("restore: asked the running instance to exit");
        wait_gone(&[sid], Duration::from_secs(3));
    }
    taskbar::restore_from_state();
    crate::log!("restore: taskbar shown");
    0
}

fn sessions() -> Vec<u32> {
    let mut out = Vec::new();
    unsafe {
        let mut info: *mut WTS_SESSION_INFOW = std::ptr::null_mut();
        let mut count = 0u32;
        if WTSEnumerateSessionsW(std::ptr::null_mut(), 0, 1, &mut info, &mut count) != 0 {
            for i in 0..count as usize {
                out.push((*info.add(i)).SessionId);
            }
            WTSFreeMemory(info as _);
        }
    }
    out
}

/// `--stop-all` (uninstaller, elevated): signal every session's instance to
/// exit cleanly; after 5 s terminate leftovers and restore this user's taskbar.
pub fn stop_all() -> i32 {
    let me = util::session_id();
    let mut signalled = Vec::new();
    for s in sessions() {
        let n = wide(&util::quit_event_name(s));
        let h = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, n.as_ptr()) };
        if !h.is_null() {
            unsafe {
                SetEvent(h);
                CloseHandle(h);
            }
            crate::log!("stop-all: signalled session {s}");
            signalled.push(s);
        }
    }
    if !signalled.contains(&me) && send("quit") {
        signalled.push(me);
    }
    if wait_gone(&signalled, Duration::from_secs(5)) {
        crate::log!("stop-all: all instances exited cleanly");
    } else {
        let n = kill_named(&["hearth.exe", "consolemode.exe"]);
        crate::log!("stop-all: terminated {n} instance(s) that did not exit in 5 s");
    }
    // The home screen has nothing to save; close it so its files can be replaced.
    let n = kill_named(&["hearth-home.exe", "consolemode-home.exe"]);
    if n > 0 {
        crate::log!("stop-all: closed {n} home screen(s)");
    }
    taskbar::restore_from_state();
    0
}

/// Terminate every process (other than this one) with one of these exe names.
fn kill_named(names: &[&str]) -> u32 {
    let mut killed = 0;
    let me = unsafe { GetCurrentProcessId() };
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return 0;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e);
        while ok != 0 {
            let name = from_wide(&e.szExeFile);
            if e.th32ProcessID != me
                && names.iter().any(|n| name.eq_ignore_ascii_case(n))
            {
                let h = OpenProcess(PROCESS_TERMINATE | SYNCHRONIZE, 0, e.th32ProcessID);
                if !h.is_null() {
                    if TerminateProcess(h, 1) != 0 {
                        WaitForSingleObject(h, 2000);
                        killed += 1;
                    }
                    CloseHandle(h);
                }
            }
            ok = Process32NextW(snap, &mut e);
        }
        CloseHandle(snap);
    }
    killed
}
