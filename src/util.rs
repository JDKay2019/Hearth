//! Small Win32 helpers: wide strings, paths, session and user identity.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, HANDLE};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, TokenUser, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
};
use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, OpenProcessToken,
};

pub fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

pub fn wide_os(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(Some(0)).collect()
}

pub fn from_wide(buf: &[u16]) -> String {
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..n])
}

/// `%ProgramData%\Hearth`
pub fn machine_dir() -> PathBuf {
    let base = std::env::var_os("ProgramData").unwrap_or_else(|| "C:\\ProgramData".into());
    PathBuf::from(base).join("Hearth")
}

/// `%ProgramData%\ConsoleMode`: the product's old name (moved by `--migrate-legacy`).
pub fn legacy_machine_dir() -> PathBuf {
    machine_dir().with_file_name("ConsoleMode")
}

/// Move what is in `old` into `new`, never overwriting; `old` goes if it ends up empty.
pub fn merge_dir(old: &std::path::Path, new: &std::path::Path) {
    if !old.is_dir() {
        return;
    }
    if !new.exists() && std::fs::rename(old, new).is_ok() {
        return;
    }
    let _ = std::fs::create_dir_all(new);
    if let Ok(rd) = std::fs::read_dir(old) {
        for e in rd.flatten() {
            let to = new.join(e.file_name());
            if to.exists() {
                if e.path().is_dir() && to.is_dir() {
                    merge_dir(&e.path(), &to);
                }
            } else {
                let _ = std::fs::rename(e.path(), &to);
            }
        }
    }
    let _ = std::fs::remove_dir(old);
}

/// Settings, art and sign-ins under the old name (`%LOCALAPPDATA%\ConsoleMode`) move to Hearth's folder.
pub fn migrate_user_dir() {
    let new = user_dir();
    merge_dir(&new.with_file_name("ConsoleMode"), &new);
}

/// `%LOCALAPPDATA%\Hearth`
pub fn user_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let profile = std::env::var_os("USERPROFILE").unwrap_or_else(|| "C:\\".into());
            PathBuf::from(profile).join("AppData").join("Local")
        });
    base.join("Hearth")
}

pub fn exe_path() -> PathBuf {
    std::env::current_exe().unwrap_or_else(|_| PathBuf::from("hearth.exe"))
}

pub fn session_id_of(pid: u32) -> Option<u32> {
    let mut id = 0u32;
    if unsafe { ProcessIdToSessionId(pid, &mut id) } != 0 {
        Some(id)
    } else {
        None
    }
}

pub fn session_id() -> u32 {
    session_id_of(unsafe { GetCurrentProcessId() }).unwrap_or(0)
}

/// String SID of the user running this process, e.g. `S-1-5-21-...`.
pub fn current_user_sid() -> Option<String> {
    unsafe {
        let mut token: HANDLE = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let mut len = 0u32;
        GetTokenInformation(token, TokenUser, null_mut(), 0, &mut len);
        let mut buf = vec![0u8; len.max(64) as usize];
        let ok = GetTokenInformation(
            token,
            TokenUser,
            buf.as_mut_ptr() as *mut _,
            buf.len() as u32,
            &mut len,
        );
        CloseHandle(token);
        if ok == 0 {
            return None;
        }
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut s: *mut u16 = null_mut();
        if ConvertSidToStringSidW(user.User.Sid, &mut s) == 0 || s.is_null() {
            return None;
        }
        let mut n = 0;
        while *s.add(n) != 0 {
            n += 1;
        }
        let out = String::from_utf16_lossy(std::slice::from_raw_parts(s, n));
        LocalFree(s as _);
        Some(out)
    }
}

/// Security attributes that let SYSTEM, Administrators and the current user
/// fully access a named kernel object. Used for the session mutex and the quit
/// event, so an elevated uninstaller in any session can open them, while other
/// standard users cannot. The descriptor is leaked on purpose (process lifetime).
pub fn object_security() -> Option<SECURITY_ATTRIBUTES> {
    let sid = current_user_sid()?;
    let sddl = wide(&format!("D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;{sid})"));
    let mut sd = null_mut();
    let ok = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            null_mut(),
        )
    };
    if ok == 0 {
        return None;
    }
    Some(SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: sd,
        bInheritHandle: 0,
    })
}

pub fn mutex_name(session: u32) -> String {
    format!("Global\\Hearth.Session.{session}")
}

pub fn quit_event_name(session: u32) -> String {
    format!("Global\\Hearth.Quit.{session}")
}

pub const WINDOW_CLASS: &str = "Hearth.Session";

/// Trim the working set. Called after state transitions so the idle footprint
/// stays small; pages fault back in cheaply on the next switch.
pub fn trim_working_set() {
    use windows_sys::Win32::System::Threading::SetProcessWorkingSetSize;
    unsafe {
        SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

pub fn message_box(text: &str, title: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONINFORMATION, MB_OK};
    let t = wide(text);
    let c = wide(title);
    unsafe {
        MessageBoxW(null_mut(), t.as_ptr(), c.as_ptr(), MB_OK | MB_ICONINFORMATION);
    }
}

/// High priority for a process while the console is starting at sign-in (when
/// everything else starts too), normal again once its window is up.
pub fn set_high_priority(process: windows_sys::Win32::Foundation::HANDLE, high: bool) {
    use windows_sys::Win32::System::Threading::{SetPriorityClass, HIGH_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS};
    unsafe {
        SetPriorityClass(process, if high { HIGH_PRIORITY_CLASS } else { NORMAL_PRIORITY_CLASS });
    }
}

pub fn set_own_priority(high: bool) {
    set_high_priority(unsafe { windows_sys::Win32::System::Threading::GetCurrentProcess() }, high);
}
