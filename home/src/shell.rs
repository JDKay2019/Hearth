//! Windows shell helpers for the Files and Apps views: installed apps and
//! their icons, opening things, file operations and the open app windows.

use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};

use eframe::egui;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn wide_path(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain(Some(0)).collect()
}

/// An app as the Start menu lists it; `id` opens it through shell:AppsFolder.
#[derive(Clone)]
pub struct AppEntry {
    pub name: String,
    pub id: String,
}

impl AppEntry {
    pub fn target(&self) -> String {
        format!("shell:AppsFolder\\{}", self.id)
    }
}

fn com_sta() {
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
}

unsafe fn take_pwstr(p: windows::core::PWSTR) -> String {
    let s = p.to_string().unwrap_or_default();
    windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
    s
}

/// Start-menu entries that aren't apps to open.
fn is_clutter(name: &str, id: &str) -> bool {
    let n = name.to_lowercase();
    let id = id.to_lowercase();
    id.starts_with("http") || id.ends_with(".url") || id.ends_with(".txt") || id.ends_with(".pdf") || id.ends_with(".chm") || id.ends_with(".htm") || id.ends_with(".html")
        || ["uninstall", "readme", "read me", "documentation", "release notes", "license", "website", "web site", "manual", "what's new", "help and support", "updater", "error reporter", "crash reporter", "bug report"].iter().any(|w| n.contains(w))
}

/// Installed apps (the shell's Applications folder), sorted by name. Blocking: call from a worker.
pub fn list_apps() -> Vec<AppEntry> {
    use windows::Win32::UI::Shell::{
        BHID_EnumItems, IEnumShellItems, IShellItem, SHGetKnownFolderItem, FOLDERID_AppsFolder, KF_FLAG_DEFAULT, SIGDN_NORMALDISPLAY,
        SIGDN_PARENTRELATIVEPARSING,
    };
    com_sta();
    let mut out: Vec<AppEntry> = Vec::new();
    unsafe {
        let Ok(folder) = SHGetKnownFolderItem::<IShellItem>(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None) else { return out };
        let Ok(en) = folder.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) else { return out };
        loop {
            let mut items = [None];
            let mut n = 0u32;
            if en.Next(&mut items, Some(&mut n)).is_err() || n == 0 {
                break;
            }
            let Some(item) = items[0].take() else { break };
            let (Ok(name), Ok(id)) = (item.GetDisplayName(SIGDN_NORMALDISPLAY), item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING)) else { continue };
            let (name, id) = (take_pwstr(name), take_pwstr(id));
            if name.is_empty() || is_clutter(&name, &id) || out.iter().any(|a| a.name.eq_ignore_ascii_case(&name)) {
                continue;
            }
            out.push(AppEntry { name, id });
        }
    }
    out.sort_by_key(|a| a.name.to_lowercase());
    out
}

/// The shell's icon for an app target or a file path, as an image.
fn icon(target: &str, size: i32) -> Option<egui::ColorImage> {
    use windows::core::{Interface, PCWSTR};
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::UI::Shell::{IShellItem, IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY};
    use windows_sys::Win32::Graphics::Gdi::{
        DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    };
    let w = wide(target);
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(w.as_ptr()), None).ok()?;
        let f: IShellItemImageFactory = item.cast().ok()?;
        let hb = f.GetImage(SIZE { cx: size, cy: size }, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK).ok()?;
        let hb = hb.0 as windows_sys::Win32::Graphics::Gdi::HBITMAP;
        let mut bm: BITMAP = std::mem::zeroed();
        GetObjectW(hb, std::mem::size_of::<BITMAP>() as i32, &mut bm as *mut _ as *mut _);
        let (bw, bh) = (bm.bmWidth, bm.bmHeight.abs());
        let mut img = None;
        if bw > 0 && bh > 0 {
            let mut bi: BITMAPINFO = std::mem::zeroed();
            bi.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: bw,
                biHeight: -bh,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            let mut px = vec![0u8; (bw * bh * 4) as usize];
            let dc = GetDC(std::ptr::null_mut());
            let lines = GetDIBits(dc, hb, 0, bh as u32, px.as_mut_ptr() as *mut _, &mut bi, DIB_RGB_COLORS);
            ReleaseDC(std::ptr::null_mut(), dc);
            if lines > 0 {
                let has_alpha = px.chunks(4).any(|c| c[3] != 0);
                for c in px.chunks_mut(4) {
                    c.swap(0, 2);
                    if !has_alpha {
                        c[3] = 255;
                    }
                }
                img = Some(egui::ColorImage::from_rgba_premultiplied([bw as usize, bh as usize], &px));
            }
        }
        DeleteObject(hb);
        img
    }
}

/// A thread that loads icons: send it targets, get back (target, image).
pub fn icon_worker(ctx: egui::Context) -> (Sender<String>, Receiver<(String, Option<egui::ColorImage>)>) {
    let (tx, rx) = channel::<String>();
    let (otx, orx) = channel();
    let _ = std::thread::Builder::new().name("icons".into()).spawn(move || {
        com_sta();
        for t in rx {
            let img = icon(&t, 96);
            if otx.send((t, img)).is_err() {
                break;
            }
            ctx.request_repaint();
        }
    });
    (tx, orx)
}

/// Open a file, folder target or app with its default handler, maximized.
pub fn open(target: &str, dir: Option<&Path>) -> bool {
    // An app that is already running (Stremio, say) passes the request to its
    // open window, which may then come to the front.
    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(windows_sys::Win32::UI::WindowsAndMessaging::ASFW_ANY) };
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWMAXIMIZED;
    let t = wide(target);
    let d = dir.map(wide_path);
    let r = unsafe {
        ShellExecuteW(std::ptr::null_mut(), std::ptr::null(), t.as_ptr(), std::ptr::null(), d.as_ref().map_or(std::ptr::null(), |d| d.as_ptr()), SW_SHOWMAXIMIZED)
    };
    r as isize > 32
}

/// The user's folders: (name, path).
pub fn known_folders() -> Vec<(&'static str, PathBuf)> {
    use windows::Win32::UI::Shell::{
        SHGetKnownFolderPath, FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Profile,
        FOLDERID_Videos, KF_FLAG_DEFAULT,
    };
    let ids = [
        ("Home", FOLDERID_Profile),
        ("Desktop", FOLDERID_Desktop),
        ("Documents", FOLDERID_Documents),
        ("Downloads", FOLDERID_Downloads),
        ("Pictures", FOLDERID_Pictures),
        ("Music", FOLDERID_Music),
        ("Videos", FOLDERID_Videos),
    ];
    ids.iter()
        .filter_map(|(n, id)| unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok().map(|p| (*n, PathBuf::from(take_pwstr(p)))) })
        .filter(|(_, p)| p.is_dir())
        .collect()
}

/// Drives: (root, label, free bytes, total bytes).
pub fn drives() -> Vec<(PathBuf, String, u64, u64)> {
    use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW};
    let mask = unsafe { GetLogicalDrives() };
    let mut out = Vec::new();
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let root = format!("{}:\\", (b'A' + i as u8) as char);
        let w = wide(&root);
        // 2 removable, 3 fixed, 4 network, 5 CD, 6 RAM disk.
        let kind = unsafe { GetDriveTypeW(w.as_ptr()) };
        if !(2..=6).contains(&kind) {
            continue;
        }
        let (mut free, mut total) = (0u64, 0u64);
        if unsafe { GetDiskFreeSpaceExW(w.as_ptr(), std::ptr::null_mut(), &mut total, &mut free) } == 0 {
            continue; // an empty card reader or disc drive
        }
        let mut label = [0u16; 128];
        let has = unsafe {
            GetVolumeInformationW(w.as_ptr(), label.as_mut_ptr(), label.len() as u32, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), 0)
        } != 0;
        let n = label.iter().position(|&c| c == 0).unwrap_or(0);
        let label = if has && n > 0 {
            String::from_utf16_lossy(&label[..n])
        } else if kind == 2 {
            "USB drive".into()
        } else {
            "Local disk".into()
        };
        out.push((PathBuf::from(&root), format!("{label} ({})", &root[..2]), free, total));
    }
    out
}

const FO_MOVE: u32 = 1;
const FO_COPY: u32 = 2;
const FO_DELETE: u32 = 3;
// Silent, no prompts, no error dialogs, and never overwrite: a clash gets "name - Copy".
const QUIET: u16 = 0x0004 | 0x0010 | 0x0200 | 0x0400;
const RENAME_ON_COLLISION: u16 = 0x0008;
const ALLOW_UNDO: u16 = 0x0040;

fn file_op(func: u32, from: &[PathBuf], to: Option<&Path>, flags: u16) -> bool {
    use windows_sys::Win32::UI::Shell::{SHFileOperationW, SHFILEOPSTRUCTW};
    // Double-null-terminated lists.
    let mut f: Vec<u16> = Vec::new();
    for p in from {
        f.extend(p.as_os_str().encode_wide());
        f.push(0);
    }
    f.push(0);
    let t: Vec<u16> = to.map(|p| p.as_os_str().encode_wide().chain([0, 0]).collect()).unwrap_or_default();
    let mut op: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
    op.wFunc = func;
    op.pFrom = f.as_ptr();
    op.pTo = if to.is_some() { t.as_ptr() } else { std::ptr::null() };
    op.fFlags = flags;
    unsafe { SHFileOperationW(&mut op) == 0 && op.fAnyOperationsAborted == 0 }
}

pub fn copy(from: &[PathBuf], to: &Path) -> bool {
    file_op(FO_COPY, from, Some(to), QUIET | RENAME_ON_COLLISION)
}

pub fn move_to(from: &[PathBuf], to: &Path) -> bool {
    file_op(FO_MOVE, from, Some(to), QUIET | RENAME_ON_COLLISION)
}

/// To the Recycle Bin.
pub fn recycle(paths: &[PathBuf]) -> bool {
    file_op(FO_DELETE, paths, None, QUIET | ALLOW_UNDO)
}

/// A local date and time for a file's FILETIME (100 ns since 1601).
pub fn file_time(ft: u64) -> String {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::Storage::FileSystem::FileTimeToLocalFileTime;
    use windows_sys::Win32::System::Time::FileTimeToSystemTime;
    let utc = FILETIME { dwLowDateTime: ft as u32, dwHighDateTime: (ft >> 32) as u32 };
    let mut local: FILETIME = unsafe { std::mem::zeroed() };
    let mut st: SYSTEMTIME = unsafe { std::mem::zeroed() };
    if ft == 0 || unsafe { FileTimeToLocalFileTime(&utc, &mut local) } == 0 || unsafe { FileTimeToSystemTime(&local, &mut st) } == 0 {
        return String::new();
    }
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("{} {} {}  {:02}:{:02}", st.wDay, MONTHS[(st.wMonth.clamp(1, 12) - 1) as usize], st.wYear, st.wHour, st.wMinute)
}

/// An app window that's open now.
#[derive(Clone)]
pub struct Window {
    pub hwnd: usize,
    pub title: String,
    pub exe: String,
}

/// Open app windows, front to back (not ours, tool windows or hidden ones).
pub fn windows() -> Vec<Window> {
    use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM};
    use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows_sys::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetWindow, GetWindowLongW, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible, GWL_EXSTYLE, GW_OWNER,
        WS_EX_TOOLWINDOW,
    };
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> i32 {
        let out = &mut *(l as *mut Vec<Window>);
        if IsWindowVisible(h) == 0 || !GetWindow(h, GW_OWNER).is_null() || GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0 {
            return 1;
        }
        let mut cloaked = 0u32;
        DwmGetWindowAttribute(h, DWMWA_CLOAKED as u32, &mut cloaked as *mut _ as *mut _, 4);
        if cloaked != 0 {
            return 1;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        if pid == std::process::id() {
            return 1;
        }
        let mut buf = [0u16; 512];
        let n = GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32);
        if n <= 0 {
            return 1;
        }
        let title = String::from_utf16_lossy(&buf[..n as usize]);
        let n = GetClassNameW(h, buf.as_mut_ptr(), buf.len() as i32);
        let class = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
        if ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd", "Windows.UI.Core.CoreWindow"].contains(&class.as_str()) || class.starts_with("Hearth") {
            return 1;
        }
        let mut exe = String::new();
        let ph = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if !ph.is_null() {
            let mut len = buf.len() as u32;
            if QueryFullProcessImageNameW(ph, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len) != 0 {
                exe = String::from_utf16_lossy(&buf[..len as usize]);
            }
            CloseHandle(ph);
        }
        if exe.to_lowercase().ends_with("\\hearth.exe") {
            return 1;
        }
        out.push(Window { hwnd: h as usize, title, exe });
        1
    }
    let mut v: Vec<Window> = Vec::new();
    unsafe { EnumWindows(Some(each), &mut v as *mut _ as LPARAM) };
    v
}

pub fn switch_to(hwnd: usize) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic, ShowWindow, SW_RESTORE};
    let h = hwnd as windows_sys::Win32::Foundation::HWND;
    unsafe {
        if IsIconic(h) != 0 {
            ShowWindow(h, SW_RESTORE);
        }
    }
    bring_to_front(hwnd);
}

/// The open window of a Start-menu app, if it has one: the same program file,
/// the same app package, or a title that is (or ends with) the app's name.
pub fn app_window<'a>(a: &AppEntry, wins: &'a [Window]) -> Option<&'a Window> {
    let file = |p: &str| p.rsplit(['\\', '/']).next().unwrap_or("").to_lowercase();
    let simple = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let id = a.id.to_lowercase();
    let name = a.name.to_lowercase();
    let package = id.split_once('!').and_then(|(p, _)| p.split_once('_')).map(|(fam, _)| format!("\\windowsapps\\{fam}_"));
    wins.iter().find(|w| {
        let exe = file(&w.exe);
        let stem = simple(exe.trim_end_matches(".exe"));
        let title = w.title.to_lowercase();
        (id.ends_with(".exe") && file(&id) == exe)
            || package.as_ref().is_some_and(|p| w.exe.to_lowercase().contains(p.as_str()))
            || (stem.len() >= 4 && stem == simple(&name))
            || title == name
            || [" - ", " \u{2013} ", " \u{2014} "].iter().any(|d| title.ends_with(&format!("{d}{name}")))
    })
}

/// Close a game's window, and end its program if it is still open after
/// `grace` (a game that ignores the request, or asks to confirm).
pub fn end_game(hwnd: usize, grace: std::time::Duration) {
    close_window(hwnd);
    std::thread::spawn(move || {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, TerminateProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE};
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowThreadProcessId, IsWindow};
        std::thread::sleep(grace);
        unsafe {
            if IsWindow(hwnd as _) == 0 {
                return;
            }
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd as _, &mut pid);
            if pid == 0 || pid == std::process::id() {
                return;
            }
            let h = OpenProcess(PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return;
            }
            let mut buf = [0u16; 512];
            let mut len = buf.len() as u32;
            let exe = if QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len) != 0 { String::from_utf16_lossy(&buf[..len as usize]) } else { String::new() };
            let name = exe.rsplit('\\').next().unwrap_or("").to_lowercase();
            // Never the shell, Steam or ourselves, whatever window was saved.
            let keep = name.is_empty() || ["explorer.exe", "steam.exe", "steamwebhelper.exe", "dwm.exe", "hearth.exe", "hearth-home.exe"].contains(&name.as_str());
            if !keep {
                crate::system::log(&format!("close game: {name} still open; ending it"));
                TerminateProcess(h, 1);
            }
            CloseHandle(h);
        }
    });
}

/// Bring a window of ours in front of a game, working around Windows'
/// focus-stealing rules (as the session manager does for the home screen).
pub fn bring_to_front(hwnd: usize) {
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYEVENTF_KEYUP, VK_MENU};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow,
    };
    let h = hwnd as windows_sys::Win32::Foundation::HWND;
    unsafe {
        let fg = GetForegroundWindow();
        let me = GetCurrentThreadId();
        let fg_tid = if fg.is_null() { 0 } else { GetWindowThreadProcessId(fg, std::ptr::null_mut()) };
        let attached = fg_tid != 0 && fg_tid != me && windows_sys::Win32::System::Threading::AttachThreadInput(me, fg_tid, 1) != 0;
        BringWindowToTop(h);
        SetForegroundWindow(h);
        if attached {
            windows_sys::Win32::System::Threading::AttachThreadInput(me, fg_tid, 0);
        }
        if GetForegroundWindow() != h {
            // Last resort: a synthetic Alt tap lifts the foreground lock.
            keybd_event(VK_MENU as u8, 0, 0, 0);
            keybd_event(VK_MENU as u8, 0, KEYEVENTF_KEYUP, 0);
            SetForegroundWindow(h);
        }
    }
}

/// Ask the window to close, as its close button would (it may ask to save).
pub fn close_window(hwnd: usize) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
    unsafe { PostMessageW(hwnd as _, WM_CLOSE, 0, 0) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clutter() {
        assert!(is_clutter("Uninstall Foo", "{x}\\unins000.exe"));
        assert!(is_clutter("Foo website", "https://foo"));
        assert!(!is_clutter("Notepad", "{1AC14E77}\\notepad.exe"));
        assert!(!is_clutter("Calculator", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"));
    }

    #[test]
    fn finds_app_windows() {
        let w = |title: &str, exe: &str| Window { hwnd: 1, title: title.into(), exe: exe.into() };
        let wins = vec![
            w("Stremio - Freedom to Stream", "C:\\Users\\x\\AppData\\Local\\Programs\\Stremio\\stremio-shell-ng.exe"),
            w("Claude", "C:\\Program Files\\WindowsApps\\Claude_1.0.0_x64__pzs8sxrjxfjjc\\app\\claude.exe"),
            w("Song - Media Player", "C:\\Windows\\System32\\ApplicationFrameHost.exe"),
            w("#general - Discord", "C:\\Users\\x\\AppData\\Local\\Discord\\app-1\\Discord.exe"),
        ];
        let app = |name: &str, id: &str| AppEntry { name: name.into(), id: id.into() };
        let find = |a: AppEntry| app_window(&a, &wins).map(|w| w.title.clone());
        assert_eq!(find(app("Stremio", "C:\\Users\\x\\AppData\\Local\\Programs\\Stremio\\stremio-shell-ng.exe")).as_deref(), Some("Stremio - Freedom to Stream"));
        assert_eq!(find(app("Claude", "Claude_pzs8sxrjxfjjc!Claude")).as_deref(), Some("Claude"));
        assert_eq!(find(app("Media Player", "Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic")).as_deref(), Some("Song - Media Player"));
        assert_eq!(find(app("Discord", "com.squirrel.Discord.Discord")).as_deref(), Some("#general - Discord"));
        assert_eq!(find(app("Calculator", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App")), None);
    }

    #[test]
    fn times() {
        assert_eq!(file_time(0), "");
        assert!(file_time(133_000_000_000_000_000).contains("2022"));
    }
}

/// The text on the clipboard, if any.
pub fn clipboard_text() -> Option<String> {
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    const CF_UNICODETEXT: u32 = 13;
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let h = GetClipboardData(CF_UNICODETEXT);
        let mut out = None;
        if !h.is_null() {
            let p = GlobalLock(h) as *const u16;
            if !p.is_null() {
                let mut n = 0;
                while *p.add(n) != 0 && n < 4096 {
                    n += 1;
                }
                out = Some(String::from_utf16_lossy(std::slice::from_raw_parts(p, n)));
                GlobalUnlock(h);
            }
        }
        CloseClipboard();
        out
    }
}

/// A program's description from its version info ("RetroArch"), if it has one.
pub fn exe_description(path: &Path) -> Option<String> {
    use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let size = unsafe { GetFileVersionInfoSizeW(wide.as_ptr(), std::ptr::null_mut()) };
    if size == 0 {
        return None;
    }
    let mut buf = vec![0u8; size as usize];
    if unsafe { GetFileVersionInfoW(wide.as_ptr(), 0, size, buf.as_mut_ptr() as *mut _) } == 0 {
        return None;
    }
    let query = |q: &str| -> Option<(*mut std::ffi::c_void, u32)> {
        let w: Vec<u16> = q.encode_utf16().chain([0]).collect();
        let mut p: *mut std::ffi::c_void = std::ptr::null_mut();
        let mut len = 0u32;
        (unsafe { VerQueryValueW(buf.as_ptr() as *const _, w.as_ptr(), &mut p, &mut len) } != 0 && !p.is_null() && len > 0).then_some((p, len))
    };
    // The first language and code page it lists.
    let (p, len) = query("\\VarFileInfo\\Translation")?;
    if len < 4 {
        return None;
    }
    let t = unsafe { std::slice::from_raw_parts(p as *const u16, 2) };
    for field in ["FileDescription", "ProductName"] {
        if let Some((p, len)) = query(&format!("\\StringFileInfo\\{:04x}{:04x}\\{field}", t[0], t[1])) {
            let s = unsafe { std::slice::from_raw_parts(p as *const u16, len as usize) };
            let text = String::from_utf16_lossy(s).trim_end_matches('\0').trim().to_string();
            if !text.is_empty() {
                return Some(text);
            }
        }
    }
    None
}

/// Steam's small "Launching..." window (an SDL_app window of steamwebhelper)
/// appears over the screen for a few seconds when a game starts: hide it.
/// Only that window, only for a minute after a launch, and any hidden one
/// still there 20 s later is shown again (it may have become a real question,
/// such as a launch option or a cloud save conflict).
pub fn hide_steam_launching() {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetClassNameW, IsWindow, ShowWindow, SW_HIDE, SW_SHOWNA};
    if crate::system::TEST_MODE.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    std::thread::spawn(|| {
        let start = std::time::Instant::now();
        let mut hidden: Vec<(usize, std::time::Instant)> = Vec::new();
        while start.elapsed() < std::time::Duration::from_secs(60) || !hidden.is_empty() {
            if start.elapsed() < std::time::Duration::from_secs(60) {
                for w in windows() {
                    if !w.exe.to_lowercase().ends_with("\\steamwebhelper.exe") || !w.title.starts_with("Launching") || hidden.iter().any(|(h, _)| *h == w.hwnd) {
                        continue;
                    }
                    let mut buf = [0u16; 64];
                    let n = unsafe { GetClassNameW(w.hwnd as HWND, buf.as_mut_ptr(), buf.len() as i32) };
                    if String::from_utf16_lossy(&buf[..n.max(0) as usize]) == "SDL_app" {
                        unsafe { ShowWindow(w.hwnd as HWND, SW_HIDE) };
                        crate::system::log(&format!("steam: hid its \"{}\" window", w.title));
                        hidden.push((w.hwnd, std::time::Instant::now()));
                    }
                }
            }
            hidden.retain(|(h, at)| {
                if unsafe { IsWindow(*h as HWND) } == 0 {
                    return false;
                }
                if at.elapsed() > std::time::Duration::from_secs(20) {
                    unsafe { ShowWindow(*h as HWND, SW_SHOWNA) };
                    crate::system::log("steam: its launch window is still open after 20 s; shown again");
                    return false;
                }
                true
            });
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
    });
}
