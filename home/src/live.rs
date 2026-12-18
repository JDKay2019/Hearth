//! The running game's live picture on the home screen.
//!
//! Windows draws it for us (a DWM thumbnail: the same live preview the taskbar
//! uses), so it costs nothing to capture. Windows puts it on top of our own
//! drawing, so it is shown only while nothing else is over that spot.

use std::path::Path;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, RECT, SIZE};
use windows_sys::Win32::Graphics::Dwm::{
    DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties, DWM_THUMBNAIL_PROPERTIES,
    DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindow};

/// The home screen's own main window (normal or test title).
fn own() -> usize {
    for t in ["Hearth Home\0", "Hearth Home (test)\0"] {
        let t: Vec<u16> = t.encode_utf16().collect();
        let h = unsafe { FindWindowW(std::ptr::null(), t.as_ptr()) };
        if !h.is_null() {
            let mut pid = 0;
            unsafe { GetWindowThreadProcessId(h, &mut pid) };
            if pid == std::process::id() {
                return h as usize;
            }
        }
    }
    0
}

/// The running game's window: the largest window of a program in the game's
/// folder, else the window the Xbox button left (remote::GAME_WINDOW).
pub fn game_window(dir: Option<&Path>, left: usize) -> Option<usize> {
    let area = |h: usize| {
        let mut r: RECT = unsafe { std::mem::zeroed() };
        unsafe { GetWindowRect(h as HWND, &mut r) };
        ((r.right - r.left).max(0) as i64) * ((r.bottom - r.top).max(0) as i64)
    };
    if let Some(dir) = dir {
        let prefix = dir.to_string_lossy().to_lowercase().trim_end_matches('\\').to_string() + "\\";
        let best = crate::shell::windows()
            .into_iter()
            .filter(|w| w.exe.to_lowercase().starts_with(&prefix))
            .max_by_key(|w| area(w.hwnd));
        if let Some(w) = best {
            return Some(w.hwnd);
        }
    }
    (left != 0 && unsafe { IsWindow(left as HWND) } != 0).then_some(left)
}

/// A live picture of one window, drawn into ours.
#[derive(Default)]
pub struct Live {
    thumb: isize,
    src: usize,
    /// Where it is (physical pixels in our window), so unchanged frames cost nothing.
    at: [i32; 4],
    /// The game's window, looked up at most once a second.
    found: Option<(Instant, Option<usize>)>,
}

impl Live {
    /// The game's window, looked up again once a second.
    pub fn window(&mut self, dir: Option<&Path>, left: usize) -> Option<usize> {
        match self.found {
            Some((at, w)) if at.elapsed() < Duration::from_secs(1) => w,
            _ => {
                let w = game_window(dir, left);
                self.found = Some((Instant::now(), w));
                w
            }
        }
    }

    /// Show `src` inside `r` (left, top, right, bottom; physical pixels),
    /// fitted to keep its shape. False if it can't be shown (minimized, gone).
    pub fn show(&mut self, src: usize, r: [i32; 4]) -> bool {
        unsafe {
            if IsWindow(src as HWND) == 0 || IsIconic(src as HWND) != 0 {
                self.hide();
                return false;
            }
            if self.thumb != 0 && self.src != src {
                self.hide();
            }
            if self.thumb == 0 {
                let dest = own();
                if dest == 0 {
                    return false;
                }
                let mut t = 0isize;
                if DwmRegisterThumbnail(dest as HWND, src as HWND, &mut t) != 0 {
                    return false;
                }
                crate::system::log(&format!("live picture: on (window {src:#x})"));
                self.thumb = t;
                self.src = src;
                self.at = [0; 4];
            }
            // Fit the game's shape inside the box.
            let mut size = SIZE { cx: 0, cy: 0 };
            DwmQueryThumbnailSourceSize(self.thumb, &mut size);
            let (bw, bh) = ((r[2] - r[0]) as f32, (r[3] - r[1]) as f32);
            let fit = if size.cx > 0 && size.cy > 0 {
                let k = (bw / size.cx as f32).min(bh / size.cy as f32);
                let (w, h) = (size.cx as f32 * k, size.cy as f32 * k);
                let (x, y) = (r[0] as f32 + (bw - w) / 2.0, r[1] as f32 + (bh - h) / 2.0);
                [x as i32, y as i32, (x + w) as i32, (y + h) as i32]
            } else {
                r
            };
            if fit != self.at {
                let p = DWM_THUMBNAIL_PROPERTIES {
                    dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY | DWM_TNP_SOURCECLIENTAREAONLY,
                    rcDestination: RECT { left: fit[0], top: fit[1], right: fit[2], bottom: fit[3] },
                    rcSource: RECT { left: 0, top: 0, right: 0, bottom: 0 },
                    opacity: 255,
                    fVisible: 1,
                    fSourceClientAreaOnly: 1,
                };
                if DwmUpdateThumbnailProperties(self.thumb, &p) != 0 {
                    self.hide();
                    return false;
                }
                self.at = fit;
            }
            true
        }
    }

    pub fn hide(&mut self) {
        if self.thumb != 0 {
            unsafe { DwmUnregisterThumbnail(self.thumb) };
            crate::system::log("live picture: off");
            self.thumb = 0;
            self.src = 0;
            self.at = [0; 4];
        }
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.hide();
    }
}

/// "under a minute", "42 min", "1 h 05 min".
pub fn play_time(d: Duration) -> String {
    let m = d.as_secs() / 60;
    match m {
        0 => "under a minute".into(),
        1..=59 => format!("{m} min"),
        _ => format!("{} h {:02} min", m / 60, m % 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn play_time_text() {
        assert_eq!(play_time(Duration::from_secs(20)), "under a minute");
        assert_eq!(play_time(Duration::from_secs(42 * 60 + 5)), "42 min");
        assert_eq!(play_time(Duration::from_secs(65 * 60)), "1 h 05 min");
    }
}
