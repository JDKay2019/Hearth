//! Button prompts drawn for the input in use: Xbox buttons, PlayStation
//! symbols, or keyboard keys. A Sony controller is recognised by its USB
//! vendor id (Steam turns it into an Xbox pad, so XInput can't tell).

use std::sync::Mutex;
use std::time::{Duration, Instant};

use eframe::egui::{Align2, Color32, CornerRadius, FontFamily, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};

use crate::theme;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Style {
    Xbox,
    PlayStation,
    Keys,
}

/// The choices in Settings › Interface › Button prompts ("" is automatic).
pub const CHOICES: &[&str] = &["", "Xbox", "PlayStation", "Keyboard"];

/// The style for a setting: a fixed one, or the input used last.
pub fn resolve(setting: &str, keys_last: bool) -> Style {
    match setting {
        "Xbox" => Style::Xbox,
        "PlayStation" => Style::PlayStation,
        "Keyboard" => Style::Keys,
        _ if keys_last => Style::Keys,
        _ if sony_connected() => Style::PlayStation,
        _ => Style::Xbox,
    }
}

/// Whether a Sony game pad is connected (checked every 3 seconds).
pub fn sony_connected() -> bool {
    static CACHE: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, v)) = *c {
        if at.elapsed() < Duration::from_secs(3) {
            return v;
        }
    }
    let v = scan_sony();
    *c = Some((Instant::now(), v));
    v
}

fn scan_sony() -> bool {
    use windows_sys::Win32::UI::Input::{GetRawInputDeviceInfoW, GetRawInputDeviceList, RAWINPUTDEVICELIST, RIDI_DEVICEINFO, RID_DEVICE_INFO, RIM_TYPEHID};
    let size = std::mem::size_of::<RAWINPUTDEVICELIST>() as u32;
    let mut n = 0u32;
    // SAFETY: a count query, then a buffer of that many entries.
    unsafe {
        if GetRawInputDeviceList(std::ptr::null_mut(), &mut n, size) != 0 || n == 0 {
            return false;
        }
        let mut list: Vec<RAWINPUTDEVICELIST> = vec![std::mem::zeroed(); n as usize];
        let got = GetRawInputDeviceList(list.as_mut_ptr(), &mut n, size);
        if got == u32::MAX {
            return false;
        }
        list.truncate(got as usize);
        list.iter().any(|d| {
            if d.dwType != RIM_TYPEHID {
                return false;
            }
            let mut info: RID_DEVICE_INFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<RID_DEVICE_INFO>() as u32;
            let mut sz = info.cbSize;
            if GetRawInputDeviceInfoW(d.hDevice, RIDI_DEVICEINFO, &mut info as *mut _ as *mut _, &mut sz) == u32::MAX {
                return false;
            }
            let hid = info.Anonymous.hid;
            // Sony, a game pad (generic desktop page, usage 5).
            info.dwType == RIM_TYPEHID && hid.dwVendorId == 0x054C && hid.usUsagePage == 1 && hid.usUsage == 5
        })
    }
}

/// The key that does what this button does (see App::keyboard).
fn key_label(button: &str) -> &str {
    match button {
        "A" => "Enter",
        "B" => "Esc",
        "X" => "X",
        "Y" => "Y",
        "\u{2261}" => "Tab",
        "" => "F2",
        "LB" => "Q",
        "RB" => "E",
        "LT" => "Z",
        "RT" => "C",
        "\u{2194}" => "\u{2190} \u{2192}",
        other => other,
    }
}

fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(crate::BOLD.into()))
}

/// The prompt's width for a button of radius `r`.
pub fn width(p: &Painter, button: &str, r: f32, style: Style) -> f32 {
    match style {
        Style::Keys => {
            let g = p.layout_no_wrap(key_label(button).to_string(), bold(r * 0.82), Color32::WHITE);
            (g.size().x + r * 1.1).max(r * 2.0)
        }
        _ if matches!(button, "LB" | "RB" | "LT" | "RT") => r * 2.5,
        Style::PlayStation if matches!(button, "\u{2261}" | "") => r * 2.5,
        _ => r * 2.0,
    }
}

/// Draw the prompt for `button` ("A", "B", "X", "Y", "LB", "RB", "≡" menu,
/// "" view, "↔" left/right) centred on `c`. Returns its rectangle.
pub fn draw(p: &Painter, c: Pos2, r: f32, button: &str, style: Style) -> Rect {
    let w = width(p, button, r, style);
    let rect = Rect::from_center_size(c, Vec2::new(w, r * 2.0));
    match style {
        Style::Keys => keycap(p, rect, key_label(button), r),
        Style::Xbox => xbox(p, rect, button, r),
        Style::PlayStation => playstation(p, rect, button, r),
    }
    rect
}

fn keycap(p: &Painter, rect: Rect, label: &str, r: f32) {
    let round = CornerRadius::same((r * 0.35) as u8);
    // A key with a little depth: a darker base under the face.
    p.rect_filled(rect.translate(Vec2::new(0.0, r * 0.12)), round, Color32::from_rgb(14, 15, 20));
    let face = rect.shrink2(Vec2::new(0.0, r * 0.06)).translate(Vec2::new(0.0, -r * 0.04));
    p.rect_filled(face, round, theme::RAISED_HI);
    p.rect_stroke(face, round, Stroke::new((r * 0.08).max(1.0), Color32::from_gray(92)), StrokeKind::Inside);
    p.text(face.center(), Align2::CENTER_CENTER, label, bold(r * 0.82), theme::TEXT);
}

/// The face buttons' backing: dark, so the coloured symbol reads on any background.
const DISC: Color32 = Color32::from_rgb(22, 24, 30);

/// Xbox prompts: Microsoft's own glyphs from Windows' icon font (Segoe Fluent
/// Icons: the ringed A B X Y, LB RB LT RT, Menu and View), on a dark disc,
/// the letters in the buttons' colours. Whole-pixel sizes and positions, so
/// they stay sharp.
fn xbox(p: &Painter, rect: Rect, button: &str, r: f32) {
    let c = Pos2::new(rect.center().x.round(), rect.center().y.round());
    let (ch, col, disc, size) = match button {
        "A" => ('\u{F093}', Color32::from_rgb(110, 204, 82), true, 2.1),
        "B" => ('\u{F094}', Color32::from_rgb(242, 82, 72), true, 2.1),
        "X" => ('\u{F096}', Color32::from_rgb(64, 140, 255), true, 2.1),
        "Y" => ('\u{F095}', Color32::from_rgb(250, 196, 48), true, 2.1),
        "LB" => ('\u{F10C}', theme::TEXT, false, 2.4),
        "RB" => ('\u{F10D}', theme::TEXT, false, 2.4),
        "LT" => ('\u{F10A}', theme::TEXT, false, 2.3),
        "RT" => ('\u{F10B}', theme::TEXT, false, 2.3),
        "\u{2261}" => ('\u{EDE3}', theme::TEXT, true, 2.1),
        "" => ('\u{EECA}', theme::TEXT, true, 2.1),
        other => {
            p.circle_filled(c, r, DISC);
            p.circle_stroke(c, r - r * 0.07, Stroke::new(r * 0.13, theme::TEXT));
            p.text(c, Align2::CENTER_CENTER, other, bold((r * 1.0).round()), theme::TEXT);
            return;
        }
    };
    if disc {
        p.circle_filled(c, r * 0.94, DISC);
    }
    crate::icons::glyph(p, c, r * size, ch, col);
}

/// PlayStation prompts: a ringed disc like the Xbox ones, the cross, circle,
/// square and triangle as solid shapes with joined corners, in their usual colours.
fn playstation(p: &Painter, rect: Rect, button: &str, r: f32) {
    use eframe::egui::epaint::PathShape;
    let c = Pos2::new(rect.center().x.round(), rect.center().y.round());
    let ring = Stroke::new(r * 0.13, theme::TEXT);
    let w = (r * 0.17).max(1.5);
    let face = || {
        p.circle_filled(c, r * 0.94, DISC);
        p.circle_stroke(c, r - r * 0.07, ring);
    };
    let pill = || {
        let body = rect.shrink2(Vec2::new(r * 0.05, r * 0.3));
        let round = CornerRadius::same((body.height() / 2.0) as u8);
        p.rect_filled(body, round, DISC);
        p.rect_stroke(body, round, ring, StrokeKind::Inside);
        body
    };
    match button {
        "A" => {
            face();
            let k = r * 0.38;
            let col = Color32::from_rgb(124, 178, 238);
            for d in [Vec2::new(1.0, 1.0), Vec2::new(1.0, -1.0)] {
                let n = Vec2::new(-d.y, d.x).normalized() * (w / 2.0);
                let (a, b) = (c - d * k, c + d * k);
                p.add(PathShape::convex_polygon(vec![a + n, b + n, b - n, a - n], col, Stroke::NONE));
            }
        }
        "B" => {
            face();
            p.circle_stroke(c, r * 0.42, Stroke::new(w, Color32::from_rgb(255, 102, 102)));
        }
        "X" => {
            face();
            let k = r * 0.36;
            let pts = vec![c + Vec2::new(-k, -k), c + Vec2::new(k, -k), c + Vec2::new(k, k), c + Vec2::new(-k, k)];
            p.add(PathShape::closed_line(pts, Stroke::new(w, Color32::from_rgb(226, 140, 200))));
        }
        "Y" => {
            face();
            let k = r * 0.46;
            let pts = vec![c + Vec2::new(0.0, -k), c + Vec2::new(k * 0.94, k * 0.62), c + Vec2::new(-k * 0.94, k * 0.62)];
            p.add(PathShape::closed_line(pts, Stroke::new(w, Color32::from_rgb(64, 226, 160))));
        }
        "LB" | "RB" | "LT" | "RT" => {
            let body = pill();
            let label = match button {
                "LB" => "L1",
                "RB" => "R1",
                "LT" => "L2",
                _ => "R2",
            };
            p.text(body.center().round(), Align2::CENTER_CENTER, label, bold((r * 0.86).round()), theme::TEXT);
        }
        // Options: three lines in a pill.
        "\u{2261}" => {
            let body = pill();
            let s = Stroke::new((r * 0.11).max(1.0), theme::TEXT);
            for k in [-1.0, 0.0, 1.0] {
                let y = (body.center().y + k * r * 0.24).round() + 0.5;
                p.line_segment([Pos2::new(c.x - r * 0.4, y), Pos2::new(c.x + r * 0.4, y)], s);
            }
        }
        // Create: three short rays in a pill.
        "" => {
            pill();
            let s = Stroke::new((r * 0.11).max(1.0), theme::TEXT);
            let o = c + Vec2::new(0.0, r * 0.3);
            for a in [-0.6f32, 0.0, 0.6] {
                let d = Vec2::new(a.sin(), -a.cos());
                p.line_segment([o + d * r * 0.15, o + d * r * 0.6], s);
            }
        }
        other => {
            face();
            p.text(c, Align2::CENTER_CENTER, other, bold((r * 1.0).round()), theme::TEXT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_settings_win() {
        assert_eq!(resolve("Xbox", true), Style::Xbox);
        assert_eq!(resolve("PlayStation", false), Style::PlayStation);
        assert_eq!(resolve("Keyboard", false), Style::Keys);
        assert_eq!(resolve("", true), Style::Keys);
        assert_eq!(key_label("A"), "Enter");
        assert_eq!(key_label(""), "F2");
    }
}
