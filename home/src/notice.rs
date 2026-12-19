//! A short notice drawn over a game ("Cyberpunk 2077 is installed"): a small
//! click-through window at the top centre of the game's screen for a few seconds.
//! It never takes the focus. The home screen sends one only while a game runs;
//! otherwise it uses its own toast.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, FillRect, GetDC, InvalidateRect, ReleaseDC, SelectObject,
    SetBkMode, SetTextColor, CLEARTYPE_QUALITY, DEFAULT_CHARSET, DT_CALCRECT, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, FW_SEMIBOLD, PAINTSTRUCT, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW, SetLayeredWindowAttributes, SetTimer, SetWindowPos, ShowWindow,
    HWND_TOPMOST, LWA_ALPHA, MSG, SWP_NOACTIVATE, SW_HIDE, SW_SHOWNOACTIVATE, WM_PAINT, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

/// How long a notice stays.
pub const SHOWN: Duration = Duration::from_secs(6);

static NOTICES: Mutex<Vec<(String, Instant)>> = Mutex::new(Vec::new());
static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// What is on show at `now`: the oldest notice that hasn't run out (they follow
/// one another), and the ones expired are dropped.
pub fn current(list: &mut Vec<(String, Instant)>, now: Instant) -> Option<String> {
    list.retain(|(_, at)| now < *at + SHOWN);
    list.iter().find(|(_, at)| *at <= now).map(|(t, _)| t.clone())
}

/// Queue a notice. The first one shows at once; later ones when the earlier
/// have gone (each lasts `SHOWN` from the moment it was queued, at most a few).
pub fn show(text: &str) {
    start();
    let mut n = NOTICES.lock().unwrap();
    let at = n.last().map_or(Instant::now(), |(_, a)| (*a + SHOWN).max(Instant::now()));
    if n.len() < 4 {
        n.push((text.to_string(), at));
    }
}

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}

fn now_text() -> Option<String> {
    current(&mut NOTICES.lock().unwrap(), Instant::now())
}

unsafe fn font() -> *mut core::ffi::c_void {
    let face = w("Segoe UI");
    CreateFontW(-24, 0, 0, 0, FW_SEMIBOLD as i32, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0, face.as_ptr())
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            tick(h);
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(h, &mut ps);
            let bg = CreateSolidBrush(rgb(16, 20, 28));
            FillRect(dc, &ps.rcPaint, bg);
            DeleteObject(bg);
            let f = font();
            let old = SelectObject(dc, f);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, rgb(240, 244, 250));
            let v: Vec<u16> = now_text().unwrap_or_default().encode_utf16().collect();
            let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect(h, &mut r);
            DrawTextW(dc, v.as_ptr(), v.len() as i32, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
            SelectObject(dc, old);
            DeleteObject(f);
            EndPaint(h, &ps);
            0
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

unsafe fn tick(h: HWND) {
    let Some(text) = now_text() else {
        ShowWindow(h, SW_HIDE);
        return;
    };
    let screen = crate::front::monitor();
    let dc = GetDC(h);
    let f = font();
    let old = SelectObject(dc, f);
    let v: Vec<u16> = text.encode_utf16().collect();
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    DrawTextW(dc, v.as_ptr(), v.len() as i32, &mut r, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
    SelectObject(dc, old);
    DeleteObject(f);
    ReleaseDC(h, dc);
    let (pw, ph) = (r.right + 56, r.bottom + 28);
    let x = (screen.left + screen.right - pw) / 2;
    let y = screen.top + 40;
    SetWindowPos(h, HWND_TOPMOST, x, y, pw, ph, SWP_NOACTIVATE);
    ShowWindow(h, SW_SHOWNOACTIVATE);
    InvalidateRect(h, std::ptr::null(), 1);
}

fn start() {
    if crate::system::TEST_MODE.load(std::sync::atomic::Ordering::Relaxed) || STARTED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let _ = std::thread::Builder::new().name("notice".into()).spawn(|| unsafe {
        let inst = GetModuleHandleW(std::ptr::null());
        let class = w("Hearth.Notice");
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst, lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
        RegisterClassW(&wc);
        let h = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class.as_ptr(),
            w("Hearth notice").as_ptr(),
            WS_POPUP,
            0,
            0,
            300,
            60,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            inst,
            std::ptr::null(),
        );
        if h.is_null() {
            return;
        }
        SetLayeredWindowAttributes(h, 0, 235, LWA_ALPHA);
        SetTimer(h, 1, 300, None);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            DispatchMessageW(&msg);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notices_expire_in_order() {
        let t0 = Instant::now();
        let mut v = vec![("one".to_string(), t0), ("two".to_string(), t0 + SHOWN)];
        assert_eq!(current(&mut v, t0 + Duration::from_secs(1)).as_deref(), Some("one"));
        // After the first has run out the next is the oldest left.
        assert_eq!(current(&mut v, t0 + SHOWN + Duration::from_secs(1)).as_deref(), Some("two"));
        assert_eq!(current(&mut v, t0 + SHOWN * 2 + Duration::from_secs(1)), None);
    }
}
