//! Screenshots of the running game: the game's own window, at full resolution,
//! as a PNG under Pictures\Hearth\<game>, then a short "saved" note on top
//! of the game.
//!
//! Windows.Graphics.Capture (what Game Bar uses) hands us the window as it is
//! composed, so none of our overlays are in it. HDR screens are captured in
//! 16-bit float and brought down to an ordinary (SDR) picture.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use windows::core::{factory, Interface};
use windows::Graphics::Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, HMONITOR, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;

use crate::{display, system};

/// One at a time: a second press while one is being taken does nothing.
static BUSY: AtomicBool = AtomicBool::new(false);

/// What is captured.
#[derive(Clone, Copy)]
enum Target {
    Window(usize),
    Monitor(HMONITOR),
}

/// 8-bit RGB, top row first.
struct Picture {
    w: u32,
    h: u32,
    rgb: Vec<u8>,
}

/// Capture the game's window (`hwnd`, 0: the monitor in front) after `delay`,
/// save it and say so on screen. Returns at once.
pub fn take(hwnd: usize, game: String, delay: Duration) {
    if BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    let spawned = std::thread::Builder::new().name("screenshot".into()).spawn(move || {
        std::thread::sleep(delay);
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let started = Instant::now();
        let result = shoot(hwnd).and_then(|p| save(&p, &folder(&game)).map(|path| (p, path)));
        let text = match &result {
            Ok((p, path)) => {
                system::log(&format!("screenshot: {}x{} in {} ms, {}", p.w, p.h, started.elapsed().as_millis(), path.display()));
                "Screenshot saved"
            }
            Err(e) => {
                system::log(&format!("screenshot: failed: {e}"));
                "Couldn't take a screenshot"
            }
        };
        BUSY.store(false, Ordering::SeqCst);
        note(hwnd, text);
    });
    if spawned.is_err() {
        BUSY.store(false, Ordering::SeqCst);
    }
}

/// The game's window as a JPEG no larger than 1600 x 900, for the AI guide
/// (nothing is saved). Call from a thread of its own.
pub(crate) fn jpeg(hwnd: usize) -> Result<Vec<u8>, String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let p = shoot(hwnd)?;
    let full = image::RgbImage::from_raw(p.w, p.h, p.rgb).ok_or("bad picture")?;
    let small = image::DynamicImage::ImageRgb8(full).thumbnail(1600, 900).into_rgb8();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 82).encode_image(&small).map_err(|e| e.to_string())?;
    Ok(out)
}

/// The window, or the monitor it is on when the window can't be captured or
/// comes out all black.
fn shoot(hwnd: usize) -> Result<Picture, String> {
    let monitor = unsafe { MonitorFromWindow(HWND(hwnd as _), MONITOR_DEFAULTTOPRIMARY) };
    let white = hdr_white(monitor);
    if hwnd != 0 {
        match capture(Target::Window(hwnd), white) {
            Ok(p) if p.rgb.iter().any(|&c| c > 8) => return Ok(p),
            Ok(_) => system::log("screenshot: the window came out black; taking the screen"),
            Err(e) => system::log(&format!("screenshot: window capture: {e}; taking the screen")),
        }
    }
    capture(Target::Monitor(monitor), white).map_err(|e| e.to_string())
}

/// On an HDR screen, how bright SDR white is (1.0 = 80 nits); None on SDR.
fn hdr_white(monitor: HMONITOR) -> Option<f32> {
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITORINFO, MONITORINFOEXW};
    let mut mi: MONITORINFOEXW = unsafe { std::mem::zeroed() };
    mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    if !unsafe { GetMonitorInfoW(monitor, &mut mi as *mut _ as *mut MONITORINFO) }.as_bool() {
        return None;
    }
    let n = mi.szDevice.iter().position(|&c| c == 0).unwrap_or(mi.szDevice.len());
    let device = String::from_utf16_lossy(&mi.szDevice[..n]);
    let screen = display::screens().into_iter().find(|s| s.device == device)?;
    (display::hdr(Some(&screen)) == Some(true)).then(|| display::sdr_white(&screen).unwrap_or(2.5))
}

fn capture(target: Target, hdr_white: Option<f32>) -> windows::core::Result<Picture> {
    unsafe {
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let item: GraphicsCaptureItem = match target {
            Target::Window(h) => interop.CreateForWindow(HWND(h as _))?,
            Target::Monitor(m) => interop.CreateForMonitor(m)?,
        };
        let (mut device, mut context): (Option<ID3D11Device>, Option<ID3D11DeviceContext>) = (None, None);
        D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context))?;
        let (device, context) = (device.ok_or_else(windows::core::Error::empty)?, context.ok_or_else(windows::core::Error::empty)?);
        let winrt: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&device.cast::<IDXGIDevice>()?)?.cast()?;
        let format = if hdr_white.is_some() { DirectXPixelFormat::R16G16B16A16Float } else { DirectXPixelFormat::B8G8R8A8UIntNormalized };
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&winrt, format, 1, item.Size()?)?;
        let session = pool.CreateCaptureSession(&item)?;
        // No pointer and no yellow border (older Windows: it stays).
        let _ = session.SetIsCursorCaptureEnabled(false);
        let _ = session.SetIsBorderRequired(false);
        session.StartCapture()?;
        let started = Instant::now();
        let frame = loop {
            match pool.TryGetNextFrame() {
                Ok(f) => break f,
                Err(e) if started.elapsed() > Duration::from_secs(2) => return Err(e),
                Err(_) => std::thread::sleep(Duration::from_millis(5)),
            }
        };
        let texture: ID3D11Texture2D = frame.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface()?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        texture.GetDesc(&mut desc);
        let size = frame.ContentSize()?;
        let (w, h) = ((size.Width.max(1) as u32).min(desc.Width), (size.Height.max(1) as u32).min(desc.Height));
        desc.Usage = D3D11_USAGE_STAGING;
        desc.BindFlags = 0;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        desc.MiscFlags = 0;
        let mut staging = None;
        device.CreateTexture2D(&desc, None, Some(&mut staging))?;
        let staging = staging.ok_or_else(windows::core::Error::empty)?;
        context.CopyResource(&staging, &texture);
        let mut map = D3D11_MAPPED_SUBRESOURCE::default();
        context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
        let mut rgb = Vec::with_capacity(w as usize * h as usize * 3);
        let bytes = if hdr_white.is_some() { 8 } else { 4 };
        for y in 0..h as usize {
            let row = std::slice::from_raw_parts((map.pData as *const u8).add(y * map.RowPitch as usize), w as usize * bytes);
            for px in row.chunks_exact(bytes) {
                match hdr_white {
                    Some(white) => {
                        for c in 0..3 {
                            let v = f16_to_f32(u16::from_le_bytes([px[c * 2], px[c * 2 + 1]]));
                            rgb.push(tone(v / white));
                        }
                    }
                    None => rgb.extend_from_slice(&[px[2], px[1], px[0]]),
                }
            }
        }
        context.Unmap(&staging, 0);
        let _ = session.Close();
        let _ = pool.Close();
        Ok(Picture { w, h, rgb })
    }
}

fn f16_to_f32(h: u16) -> f32 {
    let sign = if h & 0x8000 != 0 { -1.0 } else { 1.0 };
    let (e, m) = (((h >> 10) & 0x1f) as i32, (h & 0x3ff) as f32);
    sign * match e {
        0 => m * 2f32.powi(-24),
        31 => f32::MAX,
        _ => (1.0 + m / 1024.0) * 2f32.powi(e - 15),
    }
}

/// Linear light (1.0 = SDR white) to an sRGB byte: unchanged up to 0.8, then
/// highlights are rolled off towards white instead of clipping.
fn tone(v: f32) -> u8 {
    const KNEE: f32 = 0.8;
    let v = v.max(0.0);
    let v = if v <= KNEE { v } else { KNEE + (1.0 - KNEE) * (1.0 - (-(v - KNEE) / (1.0 - KNEE)).exp()) };
    let s = if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
    (s.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// A game's name as a folder name.
fn folder_name(game: &str) -> String {
    let clean: String = game.chars().filter(|c| !c.is_control() && !"<>:\"/\\|?*".contains(*c)).collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let clean = clean.trim_end_matches(['.', ' ']);
    if clean.is_empty() {
        "Game".into()
    } else {
        clean.into()
    }
}

/// %USERPROFILE%\Pictures\Hearth: the local folder, also when Windows'
/// "Pictures" has moved into OneDrive (nothing is uploaded).
pub(crate) fn root() -> PathBuf {
    PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join("Pictures").join("Hearth")
}

pub(crate) fn folder(game: &str) -> PathBuf {
    root().join(folder_name(game))
}

/// "<yyyy-MM-dd HH-mm-ss>.png" (with " (2)" and so on within one second).
fn save(p: &Picture, dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut t = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    let stamp = format!("{:04}-{:02}-{:02} {:02}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
    let path = (1..)
        .map(|n| dir.join(if n == 1 { format!("{stamp}.png") } else { format!("{stamp} ({n}).png") }))
        .find(|p| !p.exists())
        .ok_or("no free file name")?;
    image::save_buffer(&path, &p.rgb, p.w, p.h, image::ExtendedColorType::Rgb8).map_err(|e| e.to_string())?;
    Ok(path)
}

/// A small note at the top of the game's screen for a moment. It never takes
/// the focus or clicks, so the game plays on under it.
fn note(game: usize, text: &str) {
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if msg != WM_PAINT {
            return DefWindowProcW(h, msg, wp, lp);
        }
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let dc = BeginPaint(h, &mut ps);
        let mut r: RECT = std::mem::zeroed();
        GetClientRect(h, &mut r);
        let back = CreateSolidBrush(0x0026201c);
        FillRect(dc, &r, back);
        DeleteObject(back);
        let face: Vec<u16> = "Segoe UI\0".encode_utf16().collect();
        let font = CreateFontW(-(r.bottom * 2 / 5), 0, 0, 0, FW_SEMIBOLD as i32, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0, face.as_ptr());
        let old = SelectObject(dc, font);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, 0x00ffffff);
        let mut t = [0u16; 64];
        let n = GetWindowTextW(h, t.as_mut_ptr(), t.len() as i32);
        DrawTextW(dc, t.as_ptr(), n, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        SelectObject(dc, old);
        DeleteObject(font);
        EndPaint(h, &ps);
        0
    }

    unsafe {
        let class: Vec<u16> = "HearthShot\0".encode_utf16().collect();
        let title: Vec<u16> = text.encode_utf16().chain([0]).collect();
        let instance = GetModuleHandleW(std::ptr::null());
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(proc);
        wc.hInstance = instance;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc); // fails harmlessly the second time
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromWindow(game as HWND, MONITOR_DEFAULTTOPRIMARY), &mut mi);
        let m = mi.rcMonitor;
        let s = (m.bottom - m.top) as f32 / 1080.0;
        let (w, h) = ((380.0 * s) as i32, (64.0 * s) as i32);
        let win = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            (m.left + m.right - w) / 2,
            m.top + (48.0 * s) as i32,
            w,
            h,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        );
        if win.is_null() {
            return;
        }
        SetWindowRgn(win, CreateRoundRectRgn(0, 0, w + 1, h + 1, h, h), 0);
        SetLayeredWindowAttributes(win, 0, 235, LWA_ALPHA);
        ShowWindow(win, SW_SHOWNOACTIVATE);
        let started = Instant::now();
        let mut msg: MSG = std::mem::zeroed();
        while started.elapsed() < Duration::from_millis(2500) {
            while PeekMessageW(&mut msg, win, 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&msg);
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        DestroyWindow(win);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_names() {
        assert_eq!(folder_name("Halo: Infinite"), "Halo Infinite");
        assert_eq!(folder_name("What? / Why*..."), "What Why");
        assert_eq!(folder_name("///"), "Game");
    }

    #[test]
    fn tones() {
        assert_eq!(f16_to_f32(0x3c00), 1.0);
        assert_eq!(f16_to_f32(0x4000), 2.0);
        assert_eq!(tone(0.0), 0);
        assert_eq!(tone(0.5), 188);
        assert!(tone(1.0) < 255 && tone(1.0) > 240);
        assert_eq!(tone(20.0), 255);
    }

    /// By hand: the whole run as in the app (capture thread, note), then check the
    /// process is still alive.
    #[test]
    #[ignore]
    fn live_note_survives() {
        let title: Vec<u16> = "Hearth Home (test)\0".encode_utf16().collect();
        let h = unsafe { windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW(std::ptr::null(), title.as_ptr()) } as usize;
        for i in 0..3 {
            let t = std::thread::spawn(move || {
                unsafe {
                    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                }
                let p = shoot(h).expect("shoot");
                println!("round {i}: {}x{}", p.w, p.h);
                note(h, "Screenshot saved");
                println!("round {i}: note closed");
            });
            t.join().expect("thread");
            std::thread::sleep(Duration::from_secs(1));
        }
        println!("still alive");
    }

    /// By hand, with our own test window open (never the real session): captures
    /// it both ways (SDR and the HDR path) into SHOT_DIR.
    #[test]
    #[ignore]
    fn live_capture_test_window() {
        let dir = PathBuf::from(std::env::var("SHOT_DIR").expect("set SHOT_DIR"));
        let title: Vec<u16> = "Hearth Home (test)\0".encode_utf16().collect();
        let h = unsafe { windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW(std::ptr::null(), title.as_ptr()) } as usize;
        assert!(h != 0, "start hearth-home.exe --windowed first");
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let monitor = unsafe { MonitorFromWindow(HWND(h as _), MONITOR_DEFAULTTOPRIMARY) };
        let white = hdr_white(monitor);
        println!("screen is HDR with white {white:?}");
        for (name, white) in [("as-screen", white), ("float", Some(white.unwrap_or(1.0)))] {
            let p = capture(Target::Window(h), white).expect("capture");
            println!("{name}: {}x{}", p.w, p.h);
            println!("saved {}", save(&p, &dir.join(name)).expect("save").display());
        }
    }
}
