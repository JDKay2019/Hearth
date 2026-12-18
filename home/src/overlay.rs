//! Performance overlay: a small translucent panel drawn over games
//! (borderless and windowed; most modern games). It never takes focus or
//! clicks, and hides while the home screen is in front (except as a preview
//! while its settings are open).
//!
//! GPU numbers and FPS come from AMD's own monitoring (ADLX), the same source
//! as Adrenalin's metrics overlay; CPU usage, memory and the time from Windows.
//! What it shows, how and where is `Config`, set in Performance › Stats overlay.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

use windows_sys::Win32::Foundation::{COLORREF, FILETIME, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, FillRect,
    InvalidateRect, Polyline, SelectObject, SetBkMode, SetTextColor, CLEARTYPE_QUALITY, DEFAULT_CHARSET,
    DT_CALCRECT, DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, FW_SEMIBOLD, HDC,
    PAINTSTRUCT, PS_SOLID, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW,
    RegisterClassW, SetLayeredWindowAttributes, SetTimer, SetWindowPos, ShowWindow, HWND_TOPMOST, LWA_ALPHA, MSG,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE, WM_PAINT, WM_TIMER, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::amd::Snapshot;

/// 0 off, 1 FPS, 2 basic, 3 full, 4 custom. Changed from the Performance menu.
pub static LEVEL: AtomicU8 = AtomicU8::new(0);
/// Shown over the home screen too, while its settings are open.
pub static PREVIEW: AtomicBool = AtomicBool::new(false);
/// A game is running (set by the home screen each frame; 0 = none).
pub static RUNNING: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub const LEVELS: [&str; 5] = ["Off", "FPS", "Basic", "Full", "Custom"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Metric {
    Fps,
    FrameTime,
    GpuUsage,
    GpuClock,
    GpuTemp,
    Hotspot,
    GpuPower,
    GpuFan,
    Vram,
    CpuUsage,
    Ram,
    Time,
}

/// Every metric, in the order shown, with its name in settings.
pub const METRICS: [(Metric, &str); 12] = [
    (Metric::Fps, "FPS"),
    (Metric::FrameTime, "Frame time"),
    (Metric::GpuUsage, "GPU usage"),
    (Metric::GpuClock, "GPU clock"),
    (Metric::GpuTemp, "GPU temperature"),
    (Metric::Hotspot, "GPU hotspot"),
    (Metric::GpuPower, "GPU power"),
    (Metric::GpuFan, "GPU fan"),
    (Metric::Vram, "VRAM"),
    (Metric::CpuUsage, "CPU usage"),
    (Metric::Ram, "Memory (RAM)"),
    (Metric::Time, "Time"),
];

fn bit(m: Metric) -> u32 {
    1 << METRICS.iter().position(|(x, _)| *x == m).unwrap_or(0)
}

fn bits(ms: &[Metric]) -> u32 {
    ms.iter().map(|m| bit(*m)).sum()
}

/// The metrics a level shows (custom: the chosen ones).
pub fn preset(level: u8, custom: u32) -> u32 {
    use Metric::*;
    match level {
        0 => 0,
        1 => bits(&[Fps]),
        2 => bits(&[Fps, GpuUsage, GpuTemp, CpuUsage]),
        3 => bits(&[Fps, FrameTime, GpuUsage, GpuClock, GpuTemp, Hotspot, GpuPower, Vram, CpuUsage, Ram]),
        _ => custom,
    }
}

pub const LAYOUTS: [&str; 3] = ["Rows", "One line", "Rows with graphs"];
pub const POSITIONS: [&str; 6] = ["Top left", "Top centre", "Top right", "Bottom left", "Bottom centre", "Bottom right"];
pub const SIZES: [&str; 3] = ["Small", "Medium", "Large"];
pub const OPACITIES: [&str; 4] = ["Solid", "90%", "75%", "60%"];
pub const TINTS: [&str; 3] = ["Names", "Numbers", "Names and numbers"];

/// Colours a reading can have (name, red, green, blue).
pub const PALETTE: [(&str, u8, u8, u8); 11] = [
    ("White", 240, 242, 248),
    ("Grey", 150, 156, 170),
    ("Orange", 255, 160, 64),
    ("Red", 255, 92, 92),
    ("Pink", 236, 112, 170),
    ("Purple", 186, 120, 230),
    ("Blue", 76, 160, 255),
    ("Cyan", 64, 210, 230),
    ("Green", 70, 200, 130),
    ("Lime", 160, 230, 70),
    ("Yellow", 250, 214, 70),
];

/// Each reading's colour at first (like MangoHud: GPU green, CPU blue, VRAM purple, RAM pink).
pub const DEFAULT_COLORS: [u8; 12] = [2, 9, 8, 8, 8, 8, 8, 8, 5, 6, 4, 1];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Config {
    /// Custom metrics (bit per METRICS entry).
    pub custom: u32,
    pub layout: usize,
    pub pos: usize,
    pub size: usize,
    pub opacity: usize,
    /// Each reading's colour (index into PALETTE) and what it colours (TINTS).
    pub colors: [u8; 12],
    pub tint: usize,
}

impl Default for Config {
    fn default() -> Self {
        Config { custom: preset(3, 0), layout: 0, pos: 0, size: 1, opacity: 1, colors: DEFAULT_COLORS, tint: 0 }
    }
}

impl Config {
    /// "custom=1023,layout=0,pos=0,size=1,opacity=1"
    pub fn text(&self) -> String {
        let colors: Vec<String> = self.colors.iter().map(|c| c.to_string()).collect();
        format!("custom={},layout={},pos={},size={},opacity={},tint={},colors={}", self.custom, self.layout, self.pos, self.size, self.opacity, self.tint, colors.join("."))
    }

    pub fn parse(t: &str) -> Config {
        let mut c = Config::default();
        for part in t.split(',') {
            let Some((k, v)) = part.split_once('=') else { continue };
            if k.trim() == "colors" {
                for (i, x) in v.split('.').take(12).enumerate() {
                    if let Ok(x) = x.trim().parse::<u8>() {
                        c.colors[i] = x.min(PALETTE.len() as u8 - 1);
                    }
                }
                continue;
            }
            let Ok(v) = v.trim().parse::<u32>() else { continue };
            match k.trim() {
                "custom" => c.custom = v & ((1 << METRICS.len()) - 1),
                "layout" => c.layout = (v as usize).min(LAYOUTS.len() - 1),
                "pos" => c.pos = (v as usize).min(POSITIONS.len() - 1),
                "size" => c.size = (v as usize).min(SIZES.len() - 1),
                "opacity" => c.opacity = (v as usize).min(OPACITIES.len() - 1),
                "tint" => c.tint = (v as usize).min(TINTS.len() - 1),
                _ => {}
            }
        }
        c
    }

    pub fn shows(&self, level: u8, m: Metric) -> bool {
        preset(level, self.custom) & bit(m) != 0
    }

    pub fn color(&self, m: Metric) -> (u8, u8, u8) {
        let i = METRICS.iter().position(|(x, _)| *x == m).unwrap_or(0);
        let p = PALETTE[(self.colors[i] as usize).min(PALETTE.len() - 1)];
        (p.1, p.2, p.3)
    }
}

pub static CONFIG: Mutex<Config> = Mutex::new(Config { custom: 0, layout: 0, pos: 0, size: 1, opacity: 1, colors: DEFAULT_COLORS, tint: 0 });

pub fn config() -> Config {
    *CONFIG.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn set_config(c: Config) {
    *CONFIG.lock().unwrap_or_else(|e| e.into_inner()) = c;
}

// ----- what is measured -----

/// Windows' own numbers (the GPU's come from the AMD snapshot).
#[derive(Clone, Copy, Debug, Default)]
pub struct Sys {
    pub cpu: Option<f64>,
    /// Used and total, in GB.
    pub ram: Option<(f64, f64)>,
    /// Hours and minutes.
    pub time: (u16, u16),
}

/// The last minute of each metric, one value a second, for the graphs.
const HISTORY: usize = 60;

struct Live {
    history: Vec<(Metric, Vec<f64>)>,
    last_cpu: Option<(u64, u64)>,
    sys: Sys,
}

static mut LIVE: Live = Live { history: Vec::new(), last_cpu: None, sys: Sys { cpu: None, ram: None, time: (0, 0) } };

fn ft(f: FILETIME) -> u64 {
    (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64
}

unsafe fn sample_sys(live: &mut Live) {
    use windows_sys::Win32::System::SystemInformation::{GetLocalTime, GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows_sys::Win32::System::Threading::GetSystemTimes;
    let (mut idle, mut kernel, mut user) = (std::mem::zeroed(), std::mem::zeroed(), std::mem::zeroed());
    if GetSystemTimes(&mut idle, &mut kernel, &mut user) != 0 {
        let busy_total = (ft(kernel) + ft(user), ft(idle));
        if let Some((t0, i0)) = live.last_cpu {
            let (dt, di) = (busy_total.0.saturating_sub(t0), busy_total.1.saturating_sub(i0));
            if dt > 0 {
                live.sys.cpu = Some(100.0 * (dt.saturating_sub(di)) as f64 / dt as f64);
            }
        }
        live.last_cpu = Some(busy_total);
    }
    let mut m: MEMORYSTATUSEX = std::mem::zeroed();
    m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    if GlobalMemoryStatusEx(&mut m) != 0 {
        let gb = |b: u64| b as f64 / (1024.0 * 1024.0 * 1024.0);
        live.sys.ram = Some((gb(m.ullTotalPhys - m.ullAvailPhys), gb(m.ullTotalPhys)));
    }
    let mut t = std::mem::zeroed();
    GetLocalTime(&mut t);
    live.sys.time = (t.wHour, t.wMinute);
}

/// A metric's value as a number (for graphs), if known.
fn number(m: Metric, s: &Snapshot, sys: &Sys) -> Option<f64> {
    let g = &s.metrics;
    match m {
        Metric::Fps => g.fps.map(f64::from),
        Metric::FrameTime => g.fps.filter(|f| *f > 0).map(|f| 1000.0 / f as f64),
        Metric::GpuUsage => g.usage,
        Metric::GpuClock => g.clock.map(f64::from),
        Metric::GpuTemp => g.temp,
        Metric::Hotspot => g.hotspot,
        Metric::GpuPower => g.power,
        Metric::GpuFan => g.fan.map(f64::from),
        Metric::Vram => g.vram_mb.map(|v| v as f64 / 1024.0),
        Metric::CpuUsage => sys.cpu,
        Metric::Ram => sys.ram.map(|r| r.0),
        Metric::Time => None,
    }
}

/// Short name and value of a metric ("GPU", "97%").
pub fn cell(m: Metric, s: &Snapshot, sys: &Sys) -> (&'static str, String) {
    let v = number(m, s, sys);
    let f = |unit: &str, d: usize| v.map_or("–".to_string(), |x| format!("{x:.d$}{unit}"));
    match m {
        Metric::Fps => ("FPS", f("", 0)),
        Metric::FrameTime => ("Frame", f(" ms", 1)),
        Metric::GpuUsage => ("GPU", f("%", 0)),
        Metric::GpuClock => ("Clock", f(" MHz", 0)),
        Metric::GpuTemp => ("GPU temp", f("°C", 0)),
        Metric::Hotspot => ("Hotspot", f("°C", 0)),
        Metric::GpuPower => ("GPU power", f(" W", 0)),
        Metric::GpuFan => ("Fan", f(" RPM", 0)),
        Metric::Vram => ("VRAM", f(" GB", 1)),
        Metric::CpuUsage => ("CPU", f("%", 0)),
        Metric::Ram => ("RAM", sys.ram.map_or("–".into(), |(u, t)| format!("{u:.1} / {t:.0} GB"))),
        Metric::Time => ("Time", format!("{:02}:{:02}", sys.time.0, sys.time.1)),
    }
}

/// The one-line layout's pieces: (name, value) per reading ("GPU", "97%").
pub fn pieces(level: u8, c: &Config, s: &Snapshot, sys: &Sys) -> Vec<(Metric, &'static str, String)> {
    METRICS
        .iter()
        .filter(|(m, _)| c.shows(level, *m))
        .map(|(m, _)| {
            let (name, value) = cell(*m, s, sys);
            let name = match m {
                Metric::GpuTemp => "Temp",
                Metric::GpuPower => "Power",
                Metric::Time => "",
                _ => name,
            };
            let value = match m {
                Metric::Ram => sys.ram.map_or("–".into(), |(u, _)| format!("{u:.1} GB")),
                _ => value,
            };
            (*m, name, value)
        })
        .collect()
}

/// The one-line layout as plain text ("FPS 144 · GPU 97% · Temp 72°C").
#[cfg(test)]
pub fn line(level: u8, c: &Config, s: &Snapshot, sys: &Sys) -> String {
    pieces(level, c, s, sys).iter().map(|(_, n, v)| if n.is_empty() { v.clone() } else { format!("{n} {v}") }).collect::<Vec<_>>().join("  ·  ")
}

/// A graph's top value: fixed for percentages and temperatures, else from the data.
fn graph_top(m: Metric, data: &[f64]) -> f64 {
    match m {
        Metric::GpuUsage | Metric::CpuUsage => 100.0,
        Metric::GpuTemp | Metric::Hotspot => 110.0,
        _ => data.iter().cloned().fold(1.0, f64::max) * 1.15,
    }
}

// ----- drawing -----

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}

fn px(c: &Config) -> i32 {
    [17, 22, 30][c.size.min(2)]
}

unsafe fn font(c: &Config) -> *mut core::ffi::c_void {
    let face = w("Segoe UI");
    CreateFontW(-px(c), 0, 0, 0, FW_SEMIBOLD as i32, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0, face.as_ptr())
}

unsafe fn measure(dc: HDC, t: &str) -> (i32, i32) {
    let v: Vec<u16> = t.encode_utf16().collect();
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    DrawTextW(dc, v.as_ptr(), v.len() as i32, &mut r, DT_CALCRECT | DT_LEFT | DT_NOPREFIX | DT_SINGLELINE);
    (r.right, r.bottom)
}

unsafe fn text_at(dc: HDC, t: &str, r: RECT, flags: u32, color: COLORREF) {
    let v: Vec<u16> = t.encode_utf16().collect();
    let mut r = r;
    SetTextColor(dc, color);
    DrawTextW(dc, v.as_ptr(), v.len() as i32, &mut r, flags | DT_NOPREFIX | DT_SINGLELINE);
}

/// Lay the panel out (and draw it when `paint`); returns its size.
unsafe fn layout(dc: HDC, level: u8, c: &Config, s: &Snapshot, live: &Live, paint: bool) -> (i32, i32) {
    let pad = px(c) * 2 / 3;
    let shown: Vec<Metric> = METRICS.iter().map(|(m, _)| *m).filter(|m| c.shows(level, *m)).collect();
    let (label, value) = (rgb(150, 156, 170), rgb(240, 242, 248));
    let tint = |m: Metric| {
        let (r, g, b) = c.color(m);
        rgb(r, g, b)
    };
    let name_col = |m: Metric| if c.tint == 1 { label } else { tint(m) };
    let value_col = |m: Metric| if c.tint == 0 { value } else { tint(m) };
    if c.layout == 1 {
        let mut x = pad;
        let mut th = 0;
        let sep = "  \u{00B7}  ";
        for (i, (m, n, v)) in pieces(level, c, s, &live.sys).iter().enumerate() {
            let mut put = |t: &str, col: COLORREF| {
                let (w, h) = measure(dc, t);
                if paint {
                    text_at(dc, t, RECT { left: x, top: pad / 2, right: x + w + 4, bottom: pad / 2 + h }, DT_LEFT, col);
                }
                x += w;
                th = th.max(h);
            };
            if i > 0 {
                put(sep, label);
            }
            if !n.is_empty() {
                put(&format!("{n} "), name_col(*m));
            }
            put(v, value_col(*m));
        }
        return (x + pad, th + pad);
    }
    let cells: Vec<(Metric, &str, String)> = shown.iter().map(|m| {
        let (n, v) = cell(*m, s, &live.sys);
        (*m, n, v)
    }).collect();
    let lw = cells.iter().map(|(_, n, _)| measure(dc, n).0).max().unwrap_or(0);
    let vw = cells.iter().map(|(_, _, v)| measure(dc, v).0).max().unwrap_or(0).max(measure(dc, "000.0 ms").0);
    let row_h = px(c) * 13 / 10;
    let graphs = c.layout == 2;
    let gw = if graphs { px(c) * 5 } else { 0 };
    let gap = px(c) * 2 / 3;
    let width = pad + lw + gap + vw + if graphs { gap + gw } else { 0 } + pad;
    let height = pad / 2 + row_h * cells.len() as i32 + pad / 2;
    if paint {
        for (i, (m, n, v)) in cells.iter().enumerate() {
            let top = pad / 2 + row_h * i as i32;
            let r = |l: i32, rr: i32| RECT { left: l, top, right: rr, bottom: top + row_h };
            text_at(dc, n, r(pad, pad + lw), DT_LEFT, name_col(*m));
            text_at(dc, v, r(pad + lw + gap, pad + lw + gap + vw), DT_RIGHT, value_col(*m));
            if graphs {
                // A faint track, so an empty graph still reads as one.
                let track = CreateSolidBrush(rgb(34, 38, 48));
                let (gx, gy, gh) = (pad + lw + gap + vw + gap, top + row_h / 6, row_h * 2 / 3);
                FillRect(dc, &RECT { left: gx, top: gy, right: gx + gw, bottom: gy + gh }, track);
                DeleteObject(track);
                let data = live.history.iter().find(|(x, _)| x == m).map(|(_, d)| d.as_slice()).unwrap_or(&[]);
                if data.len() > 1 {
                    let top_v = graph_top(*m, data);
                    let pts: Vec<POINT> = data
                        .iter()
                        .enumerate()
                        .map(|(j, d)| POINT {
                            x: gx + (gw as usize * (j + HISTORY - data.len()) / (HISTORY - 1)) as i32,
                            y: gy + gh - ((d / top_v).clamp(0.0, 1.0) * gh as f64) as i32,
                        })
                        .collect();
                    let pen = CreatePen(PS_SOLID, (px(c) / 10).max(2), tint(*m));
                    let old = SelectObject(dc, pen);
                    Polyline(dc, pts.as_ptr(), pts.len() as i32);
                    SelectObject(dc, old);
                    DeleteObject(pen);
                }
            }
        }
    }
    (width, height)
}

fn snapshot() -> Snapshot {
    unsafe { (*std::ptr::addr_of!(STATE)).as_ref().and_then(|s| s.lock().ok().map(|s| s.clone())).unwrap_or_default() }
}

static mut STATE: Option<Arc<Mutex<Snapshot>>> = None;

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            tick(h);
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(h, &mut ps);
            let c = config();
            let bg = CreateSolidBrush(rgb(10, 12, 16));
            FillRect(dc, &ps.rcPaint, bg);
            DeleteObject(bg);
            let f = font(&c);
            let old = SelectObject(dc, f);
            SetBkMode(dc, TRANSPARENT as i32);
            layout(dc, level_now(), &c, &snapshot(), &*std::ptr::addr_of!(LIVE), true);
            SelectObject(dc, old);
            DeleteObject(f);
            EndPaint(h, &ps);
            0
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

/// The level shown: as set, or Full for a preview with the overlay off.
fn level_now() -> u8 {
    match LEVEL.load(Ordering::Relaxed) {
        0 if PREVIEW.load(Ordering::Relaxed) => 3,
        l => l,
    }
}

/// Once a second: sample, show over other apps (hide over the home screen
/// unless previewing), size to the content and place it on the game's screen.
unsafe fn tick(h: HWND) {
    let live = &mut *std::ptr::addr_of_mut!(LIVE);
    let s = snapshot();
    sample_sys(live);
    for (m, _) in METRICS {
        let v = number(m, &s, &live.sys);
        let slot = match live.history.iter().position(|(x, _)| *x == m) {
            Some(i) => i,
            None => {
                live.history.push((m, Vec::new()));
                live.history.len() - 1
            }
        };
        let d = &mut live.history[slot].1;
        match v {
            Some(v) => d.push(v),
            None => d.clear(),
        }
        if d.len() > HISTORY {
            d.remove(0);
        }
    }
    let (level, preview) = (level_now(), PREVIEW.load(Ordering::Relaxed));
    let c = config();
    // What is actually in front in the middle of the screen (a game started
    // through Steam often appears on top without taking the focus, so the
    // focus alone can't tell): shown unless it is the home screen.
    let r = crate::front::monitor();
    let top = crate::front::front(r);
    let ours = top.is_some_and(|(_, pid)| pid == std::process::id());
    let on = level != 0 && preset(level, c.custom) != 0;
    let want = on
        && match top {
            None => false,
            Some(_) if preview => true,
            Some((w, _)) => !ours && should_show(front_kind(w), RUNNING.load(Ordering::Relaxed) != 0, crate::vdesk::away_from_console()),
        };
    if want != WAS_SHOWN.swap(want, Ordering::Relaxed) {
        let what = top.map_or("nothing".to_string(), |(w, pid)| format!("window {w:#x}, pid {pid}"));
        crate::system::log(&format!("stats overlay: {} (in front: {what})", if want { "shown" } else { "hidden" }));
    }
    if !want {
        ShowWindow(h, SW_HIDE);
        return;
    }
    let dc = windows_sys::Win32::Graphics::Gdi::GetDC(h);
    let f = font(&c);
    let old = SelectObject(dc, f);
    let (pw, ph) = layout(dc, level, &c, &s, live, false);
    SelectObject(dc, old);
    DeleteObject(f);
    windows_sys::Win32::Graphics::Gdi::ReleaseDC(h, dc);
    let m = 16;
    let x = match c.pos % 3 {
        0 => r.left + m,
        1 => (r.left + r.right - pw) / 2,
        _ => r.right - m - pw,
    };
    let y = if c.pos < 3 { r.top + m } else { r.bottom - m - ph };
    SetLayeredWindowAttributes(h, 0, [255, 230, 191, 153][c.opacity.min(3)], LWA_ALPHA);
    SetWindowPos(h, HWND_TOPMOST, x, y, pw, ph, SWP_NOACTIVATE);
    ShowWindow(h, SW_SHOWNOACTIVATE);
    SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
    if let Some((w, _)) = top {
        follow_desktop(h, w);
    }
    InvalidateRect(h, std::ptr::null(), 1);
}

/// What the window in front is, as far as the panel is concerned.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum FrontKind {
    /// The desktop, taskbar or a File Explorer window: never a game.
    Shell,
    /// Covers its whole monitor and isn't the shell: a game, or a video.
    Full,
    /// Any other window.
    Window,
}

/// The panel is for a game (or a full-screen window, an unknown game): never
/// over the desktop, and with a game running behind, not over another
/// virtual desktop's windows or the Windows desktop.
pub fn should_show(kind: FrontKind, game_running: bool, away_from_console: bool) -> bool {
    match kind {
        FrontKind::Shell => false,
        FrontKind::Full => true,
        FrontKind::Window => game_running && !away_from_console,
    }
}

fn front_kind(w: usize) -> FrontKind {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetClassNameW;
    let mut class = [0u16; 64];
    let n = unsafe { GetClassNameW(w as HWND, class.as_mut_ptr(), class.len() as i32) }.max(0) as usize;
    let class = String::from_utf16_lossy(&class[..n]);
    if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "CabinetWClass") {
        FrontKind::Shell
    } else if crate::system::covers_monitor(w) {
        FrontKind::Full
    } else {
        FrontKind::Window
    }
}

/// Was the panel shown at the last tick (logged when it changes).
static WAS_SHOWN: AtomicBool = AtomicBool::new(false);

/// Keep the panel on the virtual desktop of the window it is drawn over:
/// Windows keeps a window on the desktop it was made on, out of sight on the
/// others (a game played on the Windows desktop with Slide on).
unsafe fn follow_desktop(h: HWND, over: usize) {
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
    use windows::Win32::UI::Shell::{IVirtualDesktopManager, VirtualDesktopManager};
    static mut MGR: Option<IVirtualDesktopManager> = None;
    let mgr = &mut *std::ptr::addr_of_mut!(MGR);
    if mgr.is_none() {
        *mgr = CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_ALL).ok();
    }
    let Some(m) = mgr.as_ref() else { return };
    let (me, there) = (windows::Win32::Foundation::HWND(h as _), windows::Win32::Foundation::HWND(over as _));
    if let (Ok(a), Ok(b)) = (m.GetWindowDesktopId(me), m.GetWindowDesktopId(there)) {
        // A zero id: on every desktop, or not placed on one.
        if a != b && b != windows::core::GUID::zeroed() && a != windows::core::GUID::zeroed() {
            let r = m.MoveWindowToDesktop(me, &b);
            crate::system::log(&format!("stats overlay: moved to the game's desktop: {r:?}"));
        }
    }
}

/// Start the overlay thread (once).
pub fn start(state: Arc<Mutex<Snapshot>>) {
    unsafe { *std::ptr::addr_of_mut!(STATE) = Some(state) };
    let _ = std::thread::Builder::new().name("overlay".into()).spawn(|| unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        let inst = GetModuleHandleW(std::ptr::null());
        let class = w("Hearth.Overlay");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: inst,
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
        let h = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class.as_ptr(),
            w("Hearth stats").as_ptr(),
            WS_POPUP,
            16,
            16,
            200,
            40,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            inst,
            std::ptr::null(),
        );
        if h.is_null() {
            return;
        }
        SetLayeredWindowAttributes(h, 0, 230, LWA_ALPHA);
        SetTimer(h, 1, 1000, None);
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
    fn panel_only_over_games() {
        use FrontKind::*;
        assert!(!should_show(Shell, true, false), "never over the desktop");
        assert!(!should_show(Window, false, false), "no game: a plain window gets nothing");
        assert!(!should_show(Window, true, true), "Windows desktop with a game behind");
        assert!(should_show(Window, true, false), "windowed game on the console desktop");
        assert!(should_show(Full, false, false), "unknown full-screen window");
        assert!(should_show(Full, true, true), "game played on the Windows desktop");
    }
    #[test]
    fn overlay_text() {
        let mut s = Snapshot::default();
        let sys = Sys { cpu: Some(23.4), ram: Some((12.06, 32.0)), time: (9, 5) };
        let c = Config::default();
        assert_eq!(line(1, &c, &s, &sys), "FPS –");
        s.metrics.fps = Some(144);
        s.metrics.usage = Some(97.4);
        s.metrics.temp = Some(71.6);
        assert_eq!(line(2, &c, &s, &sys), "FPS 144  ·  GPU 97%  ·  Temp 72°C  ·  CPU 23%");
        assert_eq!(cell(Metric::FrameTime, &s, &sys).1, "6.9 ms");
        assert_eq!(cell(Metric::Ram, &s, &sys).1, "12.1 / 32 GB");
        assert_eq!(cell(Metric::Time, &s, &sys).1, "09:05");
        let mut c2 = Config { custom: bits(&[Metric::Time, Metric::Fps]), layout: 2, pos: 5, size: 2, opacity: 3, colors: [3; 12], tint: 2 };
        assert_eq!(Config::parse(&c2.text()), c2);
        assert!(c2.shows(4, Metric::Time) && !c2.shows(4, Metric::GpuUsage) && c2.shows(3, Metric::GpuUsage));
        c2 = Config::parse("layout=9,size=x");
        assert_eq!(c2.layout, 2);
        assert_eq!(c2.size, 1);
    }
}
