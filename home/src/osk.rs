//! A controller keyboard for typing in the browser (Windows' touch keyboard
//! ignores requests from background programs on Windows 11).
//!
//! A panel along the bottom of the screen that never takes focus, so keys go
//! to whatever has it (the browser's text box). remote.rs drives it, with
//! Steam's keyboard shortcuts, each shown on its key: D-pad / left stick move,
//! A types, B closes, X backspace, Y space, LT shift, RT Enter, left stick
//! click caps lock, LB / RB move the text cursor.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen, CreateSolidBrush, DeleteDC,
    DeleteObject, DrawTextW, Ellipse, EndPaint, FillRect, GetStockObject, InvalidateRect, Polygon, RoundRect,
    SelectObject, SetBkMode, SetTextColor, ANTIALIASED_QUALITY, CLEARTYPE_QUALITY, DEFAULT_CHARSET, DT_CENTER,
    DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, FW_SEMIBOLD, HDC, NULL_BRUSH, PAINTSTRUCT, PS_SOLID, SRCCOPY, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, VIRTUAL_KEY, VK_BACK,
    VK_LEFT, VK_RETURN, VK_RIGHT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, GetSystemMetrics, PostMessageW, RegisterClassW,
    SetLayeredWindowAttributes, SetWindowPos, ShowWindow, HWND_TOPMOST, LWA_ALPHA, MSG, SM_CXSCREEN, SM_CYSCREEN,
    SWP_NOACTIVATE, SW_HIDE, SW_SHOWNOACTIVATE, WM_APP, WM_PAINT, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::{prefs, prompts};

#[derive(Clone, Copy, PartialEq)]
enum K {
    Ch(char),
    Back,
    Shift,
    Space,
    Enter,
    Left,
    Right,
    Text(&'static str),
    Caps,
    Close,
}

/// (key, width in key units)
const ROWS: &[&[(K, u8)]] = &[
    &[(K::Ch('1'), 2), (K::Ch('2'), 2), (K::Ch('3'), 2), (K::Ch('4'), 2), (K::Ch('5'), 2), (K::Ch('6'), 2), (K::Ch('7'), 2), (K::Ch('8'), 2), (K::Ch('9'), 2), (K::Ch('0'), 2), (K::Back, 3)],
    &[(K::Ch('q'), 2), (K::Ch('w'), 2), (K::Ch('e'), 2), (K::Ch('r'), 2), (K::Ch('t'), 2), (K::Ch('y'), 2), (K::Ch('u'), 2), (K::Ch('i'), 2), (K::Ch('o'), 2), (K::Ch('p'), 2), (K::Ch('/'), 3)],
    &[(K::Ch('a'), 2), (K::Ch('s'), 2), (K::Ch('d'), 2), (K::Ch('f'), 2), (K::Ch('g'), 2), (K::Ch('h'), 2), (K::Ch('j'), 2), (K::Ch('k'), 2), (K::Ch('l'), 2), (K::Ch('@'), 2), (K::Enter, 3)],
    &[(K::Shift, 3), (K::Ch('z'), 2), (K::Ch('x'), 2), (K::Ch('c'), 2), (K::Ch('v'), 2), (K::Ch('b'), 2), (K::Ch('n'), 2), (K::Ch('m'), 2), (K::Ch('.'), 2), (K::Ch('-'), 2), (K::Ch('_'), 2)],
    &[(K::Text(".com"), 3), (K::Ch(':'), 2), (K::Caps, 3), (K::Space, 6), (K::Left, 3), (K::Right, 3), (K::Close, 3)],
];

struct State {
    hwnd: HWND,
    row: usize,
    col: usize,
    shift: bool,
    caps: bool,
}

unsafe impl Send for State {}

static STATE: Mutex<State> = Mutex::new(State { hwnd: std::ptr::null_mut(), row: 1, col: 0, shift: false, caps: false });
static VISIBLE: AtomicBool = AtomicBool::new(false);
/// PlayStation symbols on the keys instead of Xbox buttons (read at each show).
static SONY: AtomicBool = AtomicBool::new(false);
static FORCE_SONY: AtomicBool = AtomicBool::new(false);
const WM_OSK_SHOW: u32 = WM_APP + 1;
const WM_OSK_HIDE: u32 = WM_APP + 2;

const UNIT: i32 = 34; // px per key unit at 1080p
const ROW_H: i32 = 72;
const PAD: i32 = 16;

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn rgb(r: u8, g: u8, b: u8) -> u32 {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}

fn scale() -> f32 {
    unsafe { GetSystemMetrics(SM_CYSCREEN) as f32 / 1080.0 }.max(0.75)
}

fn size() -> (i32, i32) {
    let units: i32 = ROWS.iter().map(|r| r.iter().map(|(_, u)| *u as i32).sum::<i32>()).max().unwrap_or(0);
    let s = scale();
    (((units * UNIT + PAD * 2) as f32 * s) as i32, ((ROWS.len() as i32 * ROW_H + PAD * 2) as f32 * s) as i32)
}

pub fn visible() -> bool {
    VISIBLE.load(Ordering::Relaxed)
}

pub fn show() {
    let h = STATE.lock().map(|s| s.hwnd).unwrap_or(std::ptr::null_mut());
    if !h.is_null() {
        VISIBLE.store(true, Ordering::Relaxed);
        unsafe { PostMessageW(h, WM_OSK_SHOW, 0, 0) };
    }
}

pub fn hide() {
    let h = STATE.lock().map(|s| s.hwnd).unwrap_or(std::ptr::null_mut());
    if !h.is_null() {
        VISIBLE.store(false, Ordering::Relaxed);
        unsafe { PostMessageW(h, WM_OSK_HIDE, 0, 0) };
    }
}

fn redraw() {
    if let Ok(s) = STATE.lock() {
        unsafe { InvalidateRect(s.hwnd, std::ptr::null(), 0) };
    }
}

/// Move the selection; columns are matched by position so rows of different widths line up.
pub fn nav(dx: i32, dy: i32) {
    if let Ok(mut s) = STATE.lock() {
        if dy != 0 {
            let centre = key_centre(s.row, s.col);
            s.row = (s.row as i32 + dy).clamp(0, ROWS.len() as i32 - 1) as usize;
            s.col = (0..ROWS[s.row].len()).min_by_key(|c| (key_centre(s.row, *c) - centre).abs()).unwrap_or(0);
        }
        if dx != 0 {
            s.col = (s.col as i32 + dx).rem_euclid(ROWS[s.row].len() as i32) as usize;
        }
    }
    redraw();
}

fn key_centre(row: usize, col: usize) -> i32 {
    let before: i32 = ROWS[row][..col].iter().map(|(_, u)| *u as i32).sum();
    before * 2 + ROWS[row][col].1 as i32
}

fn send(inputs: &[INPUT]) {
    unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
}

fn vk(k: VIRTUAL_KEY) {
    let mk = |up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: k, wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { 0 }, time: 0, dwExtraInfo: 0 } },
    };
    send(&[mk(false), mk(true)]);
}

fn text(t: &str) {
    let mut v = Vec::new();
    for u in t.encode_utf16() {
        for up in [false, true] {
            v.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT { wVk: 0, wScan: u, dwFlags: KEYEVENTF_UNICODE | if up { KEYEVENTF_KEYUP } else { 0 }, time: 0, dwExtraInfo: 0 },
                },
            });
        }
    }
    send(&v);
}

/// A: press the selected key.
pub fn press() {
    let (k, shift, upper) = match STATE.lock() {
        Ok(s) => (ROWS[s.row][s.col].0, s.shift, s.shift || s.caps),
        Err(_) => return,
    };
    match k {
        K::Ch(c) => {
            text(&if upper { c.to_uppercase().to_string() } else { c.to_string() });
            if shift {
                set_shift(false); // one capital, like a phone keyboard
            }
        }
        K::Text(t) => text(t),
        K::Back => backspace(),
        K::Space => space(),
        K::Enter => enter(),
        K::Left => cursor_left(),
        K::Right => cursor_right(),
        K::Shift => toggle_shift(),
        K::Caps => toggle_caps(),
        K::Close => hide(),
    }
}

pub fn backspace() {
    vk(VK_BACK);
}
pub fn space() {
    text(" ");
}
pub fn enter() {
    vk(VK_RETURN);
}
pub fn cursor_left() {
    vk(VK_LEFT);
}
pub fn cursor_right() {
    vk(VK_RIGHT);
}
pub fn toggle_caps() {
    if let Ok(mut s) = STATE.lock() {
        s.caps = !s.caps;
    }
    redraw();
}
pub fn toggle_shift() {
    let on = STATE.lock().map(|s| !s.shift).unwrap_or(false);
    set_shift(on);
}
fn set_shift(on: bool) {
    if let Ok(mut s) = STATE.lock() {
        s.shift = on;
    }
    redraw();
}

fn label(k: K, upper: bool) -> String {
    match k {
        K::Ch(c) if upper => c.to_uppercase().to_string(),
        K::Ch(c) => c.to_string(),
        K::Text(t) => t.to_string(),
        K::Back => "\u{232B}".into(),
        K::Shift => "Shift".into(),
        K::Space => "Space".into(),
        K::Enter => "Enter".into(),
        K::Left => "\u{2190}".into(),
        K::Right => "\u{2192}".into(),
        K::Caps => "Caps".into(),
        K::Close => "Close".into(),
    }
}

/// The button that does what this key does, named as in prompts.rs.
fn button(k: K) -> Option<&'static str> {
    match k {
        K::Back => Some("X"),
        K::Space => Some("Y"),
        K::Shift => Some("LT"),
        K::Enter => Some("RT"),
        K::Caps => Some("LS"),
        K::Left => Some("LB"),
        K::Right => Some("RB"),
        K::Close => Some("B"),
        _ => None,
    }
}

unsafe fn font(dc: HDC, face: &str, px: f32, quality: u32, t: &str, r: RECT, col: u32) {
    let f = CreateFontW(-px.round() as i32, 0, 0, 0, FW_SEMIBOLD as i32, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, quality, 0, w(face).as_ptr());
    let old = SelectObject(dc, f);
    SetTextColor(dc, col);
    let t: Vec<u16> = t.encode_utf16().collect();
    let mut r = r;
    DrawTextW(dc, t.as_ptr(), t.len() as i32, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
    SelectObject(dc, old);
    DeleteObject(f);
}

/// A button glyph of radius `r` centred on (x, y), in the look of prompts.rs.
/// `ink` / `back` are the key's text and fill colours.
unsafe fn glyph(dc: HDC, button: &str, x: i32, y: i32, r: f32, ink: u32, back: u32) {
    let sony = SONY.load(Ordering::Relaxed);
    let px = |v: f32| (v * r).round() as i32;
    let around = |half: i32| RECT { left: x - half, top: y - px(1.3), right: x + half, bottom: y + px(1.3) };
    let disc = rgb(22, 24, 30);
    let text = rgb(236, 238, 245);
    let shape = |fill: Option<u32>, line: u32| {
        let brush = match fill {
            Some(c) => CreateSolidBrush(c),
            None => GetStockObject(NULL_BRUSH),
        };
        let pen = CreatePen(PS_SOLID, px(0.16).max(1), line);
        (SelectObject(dc, brush), SelectObject(dc, pen))
    };
    let done = |old: (*mut core::ffi::c_void, *mut core::ffi::c_void)| {
        DeleteObject(SelectObject(dc, old.0)); // harmless on the stock brush
        DeleteObject(SelectObject(dc, old.1));
    };
    let face = matches!(button, "B" | "X" | "Y");
    if !sony && button != "LS" {
        // Segoe Fluent Icons, as the home screen's Xbox prompts.
        let (ch, col, size) = match button {
            "B" => ("\u{F094}", rgb(242, 82, 72), 2.1),
            "X" => ("\u{F096}", rgb(64, 140, 255), 2.1),
            "Y" => ("\u{F095}", rgb(250, 196, 48), 2.1),
            "LB" => ("\u{F10C}", ink, 2.5),
            "RB" => ("\u{F10D}", ink, 2.5),
            "LT" => ("\u{F10A}", ink, 2.4),
            _ => ("\u{F10B}", ink, 2.4),
        };
        if face {
            let old = shape(Some(disc), disc);
            Ellipse(dc, x - px(0.95), y - px(0.95), x + px(0.95), y + px(0.95));
            done(old);
        }
        font(dc, "Segoe Fluent Icons", size * r, ANTIALIASED_QUALITY as u32, ch, around(px(1.6)), col);
        return;
    }
    let pill = matches!(button, "LB" | "RB" | "LT" | "RT");
    let old = shape(Some(if face || button == "LS" || pill { disc } else { back }), text);
    if pill {
        RoundRect(dc, x - px(1.25), y - px(0.8), x + px(1.25), y + px(0.8), px(1.0), px(1.0));
    } else {
        Ellipse(dc, x - px(1.0), y - px(1.0), x + px(1.0), y + px(1.0));
    }
    done(old);
    let label = match button {
        "LB" => "L1",
        "RB" => "R1",
        "LT" => "L2",
        "RT" => "R2",
        "LS" if sony => "L3",
        "LS" => "LS",
        other => {
            let col = match other {
                "B" => rgb(255, 102, 102),
                "X" => rgb(226, 140, 200),
                _ => rgb(64, 226, 160),
            };
            let old = shape(None, col);
            let pt = |dx: f32, dy: f32| POINT { x: x + px(dx), y: y + px(dy) };
            match other {
                "B" => {
                    Ellipse(dc, x - px(0.48), y - px(0.48), x + px(0.48), y + px(0.48));
                }
                "X" => {
                    let p = [pt(-0.4, -0.4), pt(0.4, -0.4), pt(0.4, 0.4), pt(-0.4, 0.4)];
                    Polygon(dc, p.as_ptr(), 4);
                }
                _ => {
                    let p = [pt(0.0, -0.52), pt(0.49, 0.32), pt(-0.49, 0.32)];
                    Polygon(dc, p.as_ptr(), 3);
                }
            }
            done(old);
            return;
        }
    };
    font(dc, "Segoe UI", r * 1.05, CLEARTYPE_QUALITY as u32, label, around(px(1.3)), text);
}

unsafe fn paint(h: HWND) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let dc = BeginPaint(h, &mut ps);
    let (cw, ch) = size();
    // Double-buffered.
    let mem = CreateCompatibleDC(dc);
    let bmp = CreateCompatibleBitmap(dc, cw, ch);
    let old_bmp = SelectObject(mem, bmp);
    let bg = CreateSolidBrush(rgb(18, 20, 28));
    FillRect(mem, &RECT { left: 0, top: 0, right: cw, bottom: ch }, bg);
    DeleteObject(bg);
    let s = scale();
    SetBkMode(mem, TRANSPARENT as i32);
    let (row, col, shift, caps) = STATE.lock().map(|st| (st.row, st.col, st.shift, st.caps)).unwrap_or((0, 0, false, false));
    for (r, keys) in ROWS.iter().enumerate() {
        let mut x = PAD as f32 * s;
        let y = (PAD + r as i32 * ROW_H) as f32 * s;
        for (c, (k, units)) in keys.iter().enumerate() {
            let kw = (*units as i32 * UNIT) as f32 * s;
            let rect = RECT { left: (x + 3.0 * s) as i32, top: (y + 4.0 * s) as i32, right: (x + kw - 3.0 * s) as i32, bottom: (y + (ROW_H - 4) as f32 * s) as i32 };
            let selected = r == row && c == col;
            let on = (*k == K::Shift && shift) || (*k == K::Caps && caps);
            let fill = if selected { rgb(235, 238, 245) } else if on { rgb(70, 110, 200) } else { rgb(40, 44, 56) };
            let ink = if selected { rgb(16, 16, 16) } else { rgb(230, 232, 240) };
            let b = CreateSolidBrush(fill);
            FillRect(mem, &rect, b);
            DeleteObject(b);
            // With a glyph in the top right corner, the label sits a little low and left.
            let mark = button(*k);
            let mut tr = rect;
            if mark.is_some() {
                tr.top += (12.0 * s) as i32;
                tr.right -= (16.0 * s) as i32;
            }
            font(mem, "Segoe UI", 26.0 * s, CLEARTYPE_QUALITY as u32, &label(*k, shift || caps), tr, ink);
            if let Some(m) = mark {
                let gr = 11.0 * s;
                let gx = rect.right - (gr * 1.3 + 3.0 * s) as i32;
                glyph(mem, m, gx, rect.top + (gr + 4.0 * s) as i32, gr, ink, fill);
            }
            x += kw;
        }
    }
    BitBlt(dc, 0, 0, cw, ch, mem, 0, 0, SRCCOPY);
    SelectObject(mem, old_bmp);
    DeleteObject(bmp);
    DeleteDC(mem);
    EndPaint(h, &ps);
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            paint(h);
            0
        }
        WM_OSK_SHOW => {
            // A controller is driving it, so never keyboard-key prompts.
            let setting = prefs::prompts();
            let setting = if setting == "Keyboard" { "" } else { &setting };
            SONY.store(prompts::resolve(setting, false) == prompts::Style::PlayStation || FORCE_SONY.load(Ordering::Relaxed), Ordering::Relaxed);
            let (cw, ch) = size();
            let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
            SetWindowPos(h, HWND_TOPMOST, (sw - cw) / 2, sh - ch - (24.0 * scale()) as i32, cw, ch, SWP_NOACTIVATE);
            ShowWindow(h, SW_SHOWNOACTIVATE);
            InvalidateRect(h, std::ptr::null(), 0);
            0
        }
        WM_OSK_HIDE => {
            ShowWindow(h, SW_HIDE);
            0
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

/// For --keyboard-preview --ps.
pub fn preview_sony() {
    FORCE_SONY.store(true, Ordering::Relaxed);
}

/// Create the (hidden) keyboard window on its own thread.
pub fn start() {
    let _ = std::thread::Builder::new().name("osk".into()).spawn(|| unsafe {
        let inst = GetModuleHandleW(std::ptr::null());
        let class = w("Hearth.Keyboard");
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst, lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
        RegisterClassW(&wc);
        let h = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class.as_ptr(),
            w("Hearth keyboard").as_ptr(),
            WS_POPUP,
            0,
            0,
            100,
            100,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            inst,
            std::ptr::null(),
        );
        if h.is_null() {
            return;
        }
        SetLayeredWindowAttributes(h, 0, 240, LWA_ALPHA);
        if let Ok(mut s) = STATE.lock() {
            s.hwnd = h;
        }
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
    fn rows_line_up_when_moving_down() {
        // From "0" (row 0, col 9) down lands near the right of the next row.
        assert_eq!(key_centre(0, 0), 2);
        let centre = key_centre(0, 9);
        let col = (0..ROWS[1].len()).min_by_key(|c| (key_centre(1, *c) - centre).abs()).unwrap();
        assert_eq!(col, 9);
    }
}
