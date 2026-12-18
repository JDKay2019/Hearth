//! Cover / splash screen: a topmost window over every monitor that never takes
//! focus. Shown while Game Mode starts (or Steam restarts), so the desktop,
//! the taskbar blink and Steam's splash never show. On the primary monitor it
//! draws the Hearth wordmark in the chosen style (splashgeo.rs); the home screen
//! draws the very same splash for its first frames, so the handover is seamless.
//! It always times out, so it can't strand the user.

use std::ptr::{null, null_mut};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, AtomicU8, Ordering};

use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::splashgeo as geo;
use crate::util::wide;

const CLASS: &str = "Hearth.Cover";
const T_ANIM: usize = 1;
/// Animation frame time while visible (no timer at all while hidden).
const FRAME_MS: u32 = 40;

pub const WORDMARK: &str = "Hearth";

/// --splash-preview: an ordinary window, for checking the look without covering the screen.
static PREVIEW: AtomicBool = AtomicBool::new(false);
/// The splash style (splashgeo::STYLES), read from home.ini when the cover starts.
static STYLE: AtomicU8 = AtomicU8::new(STYLE_UNKNOWN);
/// Not read yet: the cover shows its plain background until it is (reading
/// home.ini took seconds at sign-in, and the splash must not wait for it).
const STYLE_UNKNOWN: u8 = u8::MAX;

fn rgb(c: geo::Rgb) -> COLORREF {
    c.0 as u32 | (c.1 as u32) << 8 | (c.2 as u32) << 16
}

fn now_ms() -> u64 {
    unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() }
}

/// The style the home screen's Settings saved.
fn saved_style() -> u8 {
    geo::style_from_ini(&std::fs::read_to_string(crate::util::user_dir().join("home.ini")).unwrap_or_default())
}

/// Shapes are drawn this many times larger off screen and scaled down, which
/// smooths their edges (GDI draws none).
const SS: i32 = 2;

unsafe fn paint(h: HWND) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let hdc = BeginPaint(h, &mut ps);
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(h, &mut rc);
    let (w, hgt) = (rc.right - rc.left, rc.bottom - rc.top);

    // Double-buffered, so nothing flickers.
    let mem = CreateCompatibleDC(hdc);
    let bmp = CreateCompatibleBitmap(hdc, w, hgt);
    let old_bmp = SelectObject(mem, bmp);
    let bg = CreateSolidBrush(rgb(geo::BG));
    FillRect(mem, &rc, bg);
    DeleteObject(bg);

    // Primary monitor, in this window's client coordinates (the preview
    // window stands in for the monitor).
    let (ox, oy, pw, ph) = if PREVIEW.load(Ordering::Relaxed) {
        (0, 0, w, hgt)
    } else {
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        (-vx, -vy, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN))
    };
    let style = STYLE.load(Ordering::Relaxed);
    let scene = if style == STYLE_UNKNOWN { Vec::new() } else { geo::scene(style, ox as f32, oy as f32, pw as f32, ph as f32, now_ms()) };
    draw_shapes(mem, &scene);

    // The wordmark waits for its font; the background and shapes never do.
    let font = cover_font(ph);
    if !font.is_null() {
        let old_font = SelectObject(mem, font);
        SetBkMode(mem, TRANSPARENT as i32);
        let half = (geo::TEXT_H * ph as f32) as i32;
        for p in &scene {
            if let geo::Prim::Text { x, y, rgb: c, clip } = p {
                let saved = SaveDC(mem);
                if let Some((a, b)) = clip {
                    IntersectClipRect(mem, *a as i32, 0, *b as i32 + 1, hgt);
                }
                SetTextColor(mem, rgb(*c));
                let mut text = wide(WORDMARK);
                let (cx, cy) = (*x as i32, *y as i32);
                let mut tr = RECT { left: cx - pw, top: cy - half, right: cx + pw, bottom: cy + half };
                DrawTextW(mem, text.as_mut_ptr(), -1, &mut tr, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
                RestoreDC(mem, saved);
            }
        }
        SelectObject(mem, old_font);
    }

    BitBlt(hdc, 0, 0, w, hgt, mem, 0, 0, SRCCOPY);
    SelectObject(mem, old_bmp);
    DeleteObject(bmp);
    DeleteDC(mem);
    EndPaint(h, &ps);
}

/// Discs, lines and bars, drawn SS times larger in a bitmap of just their area
/// and scaled down into `dc`.
unsafe fn draw_shapes(dc: HDC, scene: &[geo::Prim]) {
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    let mut grow = |x: f32, y: f32, pad: f32| {
        x0 = x0.min(x - pad);
        y0 = y0.min(y - pad);
        x1 = x1.max(x + pad);
        y1 = y1.max(y + pad);
    };
    for p in scene {
        match p {
            geo::Prim::Disc { x, y, r, .. } => grow(*x, *y, *r + 2.0),
            geo::Prim::Line { pts, w, .. } => pts.iter().for_each(|(x, y)| grow(*x, *y, *w + 2.0)),
            geo::Prim::Bar { x0, y0, x1, y1, .. } => {
                grow(*x0, *y0, 2.0);
                grow(*x1, *y1, 2.0);
            }
            geo::Prim::Text { .. } => {}
        }
    }
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let (bx, by) = (x0.floor() as i32, y0.floor() as i32);
    let (bw, bh) = (x1.ceil() as i32 - bx, y1.ceil() as i32 - by);
    let ss = CreateCompatibleDC(dc);
    let bmp = CreateCompatibleBitmap(dc, bw * SS, bh * SS);
    let old_bmp = SelectObject(ss, bmp);
    let bg = CreateSolidBrush(rgb(geo::BG));
    FillRect(ss, &RECT { left: 0, top: 0, right: bw * SS, bottom: bh * SS }, bg);
    DeleteObject(bg);
    let k = SS as f32;
    let at = |x: f32, y: f32| (((x - bx as f32) * k).round() as i32, ((y - by as f32) * k).round() as i32);
    for p in scene {
        match p {
            geo::Prim::Disc { x, y, r, rgb: c } => {
                let b = CreateSolidBrush(rgb(*c));
                let ob = SelectObject(ss, b);
                let op = SelectObject(ss, GetStockObject(NULL_PEN));
                let (l, t) = at(x - r, y - r);
                let (rr, bb) = at(x + r, y + r);
                Ellipse(ss, l, t, rr + 1, bb + 1);
                SelectObject(ss, op);
                SelectObject(ss, ob);
                DeleteObject(b);
            }
            geo::Prim::Line { pts, w, rgb: c } => {
                let lb = LOGBRUSH { lbStyle: BS_SOLID, lbColor: rgb(*c), lbHatch: 0 };
                let pen = ExtCreatePen((PS_GEOMETRIC | PS_SOLID | PS_ENDCAP_ROUND | PS_JOIN_ROUND) as u32, (w * k).round().max(1.0) as u32, &lb, 0, null());
                let op = SelectObject(ss, pen);
                let pp: Vec<POINT> = pts.iter().map(|(x, y)| at(*x, *y)).map(|(x, y)| POINT { x, y }).collect();
                Polyline(ss, pp.as_ptr(), pp.len() as i32);
                SelectObject(ss, op);
                DeleteObject(pen);
            }
            geo::Prim::Bar { x0, y0, x1, y1, rgb: c } => {
                let b = CreateSolidBrush(rgb(*c));
                let (l, t) = at(*x0, *y0);
                let (r, bt) = at(*x1, *y1);
                FillRect(ss, &RECT { left: l, top: t, right: r.max(l), bottom: bt.max(t + 1) }, b);
                DeleteObject(b);
            }
            geo::Prim::Text { .. } => {}
        }
    }
    SetStretchBltMode(dc, HALFTONE);
    SetBrushOrgEx(dc, 0, 0, null_mut());
    StretchBlt(dc, bx, by, bw, bh, ss, 0, 0, bw * SS, bh * SS, SRCCOPY);
    SelectObject(ss, old_bmp);
    DeleteObject(bmp);
    DeleteDC(ss);
}

/// The wordmark font for a primary monitor `ph` pixels high.
unsafe fn make_font(ph: i32) -> HFONT {
    let face = wide("Segoe UI Light");
    CreateFontW(
        -((geo::TEXT_H * ph as f32).round() as i32),
        0,
        0,
        0,
        FW_LIGHT as i32,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        OUT_TT_PRECIS as u32,
        CLIP_DEFAULT_PRECIS as u32,
        CLEARTYPE_QUALITY as u32,
        (DEFAULT_PITCH | FF_SWISS) as u32,
        face.as_ptr(),
    )
}

/// The cover's font, made once on a thread of its own: at sign-in a GDI font
/// can take seconds (font cache still starting), and the splash waited for it.
static FONT: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
static FONT_H: AtomicI32 = AtomicI32::new(0);
static FONT_LOADING: AtomicBool = AtomicBool::new(false);

/// The font for height `ph`, or null while it is still being made.
unsafe fn cover_font(ph: i32) -> HFONT {
    let f = FONT.load(Ordering::Acquire);
    if !f.is_null() && FONT_H.load(Ordering::Acquire) == ph {
        return f;
    }
    if !FONT_LOADING.swap(true, Ordering::AcqRel) {
        std::thread::spawn(move || {
            let t = std::time::Instant::now();
            let f = unsafe { make_font(ph) };
            let ms = t.elapsed().as_millis();
            if ms > 200 {
                crate::log!("cover: wordmark font took {ms} ms");
            }
            FONT_H.store(ph, Ordering::Release);
            let old = FONT.swap(f, Ordering::AcqRel);
            if !old.is_null() {
                unsafe { DeleteObject(old) };
            }
            FONT_LOADING.store(false, Ordering::Release);
        });
    }
    null_mut()
}

/// Start making the font now, before the cover is first shown.
pub fn preload_font() {
    unsafe {
        cover_font(GetSystemMetrics(SM_CYSCREEN));
    }
}

unsafe extern "system" fn cover_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_SETCURSOR => {
            SetCursor(null_mut()); // no stray mouse pointer on the splash
            1
        }
        WM_ERASEBKGND => 1, // painted in full by WM_PAINT
        WM_PAINT => {
            paint(h);
            0
        }
        WM_COVER_SHOW => {
            if WANT_VISIBLE.load(Ordering::SeqCst) {
                do_show(h);
            }
            0
        }
        WM_COVER_HIDE => {
            if !WANT_VISIBLE.load(Ordering::SeqCst) {
                do_hide(h);
            }
            0
        }
        WM_TIMER if wp == T_ANIM => {
            InvalidateRect(h, null(), 0);
            // Stay above anything that appears during sign-in (the taskbar is topmost too).
            SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            0
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

/// The cover window, owned by a thread of its own. At sign-in creating and
/// showing a window took 2 s and 3 s on this PC; on the session's thread that
/// kept the splash (and everything after it) waiting. The session only posts
/// what it wants; the cover thread applies it as soon as its window exists.
static COVER_HWND: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
/// A second cover that stays on the desktop the session started on, so the
/// slide to the console desktop shows the splash on both sides.
static STAY_HWND: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
static WANT_VISIBLE: AtomicBool = AtomicBool::new(false);
static WANT_CONSOLE: AtomicBool = AtomicBool::new(false);
static ON_SCREEN: AtomicBool = AtomicBool::new(false);
static LOGGED_FIRST_SHOW: AtomicBool = AtomicBool::new(false);
const WM_COVER_SHOW: u32 = WM_APP + 1;
const WM_COVER_HIDE: u32 = WM_APP + 2;

pub struct Cover {
    pub visible: bool,
}

fn cover_hwnd() -> HWND {
    COVER_HWND.load(Ordering::SeqCst) as HWND
}

unsafe fn do_show(h: HWND) {
    let t = std::time::Instant::now();
    let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
    let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
    let w = GetSystemMetrics(SM_CXVIRTUALSCREEN);
    let hh = GetSystemMetrics(SM_CYVIRTUALSCREEN);
    if IsWindowVisible(h) == 0 {
        SetTimer(h, T_ANIM, FRAME_MS, None);
    }
    SetWindowPos(h, HWND_TOPMOST, x, y, w, hh, SWP_SHOWWINDOW | SWP_NOACTIVATE);
    let placed = t.elapsed().as_millis();
    ON_SCREEN.store(true, Ordering::SeqCst);
    UpdateWindow(h); // paint now, not when the queue gets to it
    if !LOGGED_FIRST_SHOW.swap(true, Ordering::SeqCst) {
        crate::log!("cover: on screen (shown in {placed} ms, painted {} ms)", t.elapsed().as_millis());
    }
}

unsafe fn do_hide(h: HWND) {
    if IsWindowVisible(h) != 0 {
        KillTimer(h, T_ANIM);
        ShowWindow(h, SW_HIDE);
    }
    ON_SCREEN.store(false, Ordering::SeqCst);
}

/// Post a show or hide to both cover windows.
fn post_both(msg: u32) {
    for h in [cover_hwnd(), STAY_HWND.load(Ordering::SeqCst) as HWND] {
        if !h.is_null() {
            unsafe {
                PostMessageW(h, msg, 0, 0);
            }
        }
    }
}

fn cover_thread() {
    let t = std::time::Instant::now();
    unsafe {
        // No typing on the splash: skip the input method set-up for this thread.
        windows_sys::Win32::UI::Input::Ime::ImmDisableIME(0);
        let hinst = GetModuleHandleW(null());
        let class = wide(CLASS);
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(cover_proc);
        wc.hInstance = hinst;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        let make = || {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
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
            )
        };
        let hwnd = make();
        let stay = make();
        if hwnd.is_null() {
            crate::log!("cover: could not create window ({})", std::io::Error::last_os_error());
            return;
        }
        let ms = t.elapsed().as_millis();
        if ms > 100 {
            crate::log!("cover: window created in {ms} ms");
        }
        COVER_HWND.store(hwnd as *mut c_void, Ordering::SeqCst);
        STAY_HWND.store(stay as *mut c_void, Ordering::SeqCst);
        // Whatever the session asked for before the windows existed.
        if WANT_VISIBLE.load(Ordering::SeqCst) {
            if !stay.is_null() {
                do_show(stay);
            }
            do_show(hwnd);
        }
        if WANT_CONSOLE.load(Ordering::SeqCst) && !crate::vdesk::move_own_window(hwnd) {
            crate::log!("vdesk: could not move the cover screen to the console desktop");
        }
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

impl Cover {
    /// Start the cover thread (its window is made there, hidden).
    pub fn new() -> Cover {
        preload_font();
        std::thread::spawn(cover_thread);
        Cover { visible: false }
    }

    pub fn show(&mut self) {
        self.visible = true;
        WANT_VISIBLE.store(true, Ordering::SeqCst);
        post_both(WM_COVER_SHOW);
        // After asking for it: each time, as Settings may have changed it.
        STYLE.store(saved_style(), Ordering::Relaxed);
    }

    pub fn hide(&mut self) {
        self.visible = false;
        WANT_VISIBLE.store(false, Ordering::SeqCst);
        post_both(WM_COVER_HIDE);
    }

    /// Put the cover on the console desktop (now, or once its window exists).
    pub fn move_to_console(&self) -> bool {
        WANT_CONSOLE.store(true, Ordering::SeqCst);
        let h = cover_hwnd();
        h.is_null() || crate::vdesk::move_own_window(h)
    }
}

/// `--splash-preview`: the splash in an ordinary 1280x720 window (not topmost,
/// not full screen) until it is closed or `secs` pass.
pub fn preview(secs: u32, style: Option<u8>) -> i32 {
    PREVIEW.store(true, Ordering::Relaxed);
    STYLE.store(style.unwrap_or_else(saved_style), Ordering::Relaxed);
    unsafe {
        let hinst = GetModuleHandleW(null());
        let class = wide("Hearth.SplashPreview");
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(preview_proc);
        wc.hInstance = hinst;
        wc.lpszClassName = class.as_ptr();
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        RegisterClassW(&wc);
        let title = wide("Hearth splash preview");
        let mut r = RECT { left: 0, top: 0, right: 1280, bottom: 720 };
        AdjustWindowRect(&mut r, WS_OVERLAPPEDWINDOW, 0);
        let h = CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            r.right - r.left,
            r.bottom - r.top,
            null_mut(),
            null_mut(),
            hinst,
            null(),
        );
        if h.is_null() {
            return 1;
        }
        SetTimer(h, T_ANIM, FRAME_MS, None);
        SetTimer(h, 2, secs.max(1) * 1000, None);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&msg);
        }
    }
    0
}

unsafe extern "system" fn preview_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            paint(h);
            0
        }
        WM_TIMER if wp == T_ANIM => {
            InvalidateRect(h, null(), 0);
            0
        }
        WM_TIMER => {
            DestroyWindow(h);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}


/// `--cover-test [secs] [style]`: the real cover (its own thread, topmost,
/// every monitor) for `secs` seconds, then hidden and the process ends. For
/// checking the threaded set-up without a session.
pub fn test(secs: u32, style: Option<u8>) -> i32 {
    let mut c = Cover::new();
    c.show();
    if let Some(s) = style {
        STYLE.store(s, Ordering::Relaxed);
    }
    std::thread::sleep(std::time::Duration::from_secs(secs.max(1) as u64));
    c.hide();
    std::thread::sleep(std::time::Duration::from_millis(300));
    let gone = !ON_SCREEN.load(Ordering::SeqCst);
    crate::log!("cover-test: hidden again: {gone}");
    if gone { 0 } else { 1 }
}
