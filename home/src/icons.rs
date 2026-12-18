//! Status icons for the top bar (network, Bluetooth, volume, battery), drawn
//! as shapes so they don't depend on what the font has. `c` is the icon's
//! centre and `h` its height; `on` is the ink, `off` the dimmed parts.

use eframe::egui::{Color32, Painter, Pos2, Shape, Stroke, Vec2};

/// A glyph from Segoe Fluent Icons (Windows 11's own icons), drawn at the font's
/// exact size so it stays sharp; `h` is the glyph size.
pub fn glyph(p: &Painter, c: Pos2, h: f32, ch: char, col: Color32) {
    let font = eframe::egui::FontId::new(h.round(), eframe::egui::FontFamily::Name(crate::ICONS.into()));
    p.text(Pos2::new(c.x.round(), c.y.round()), eframe::egui::Align2::CENTER_CENTER, ch, font, col);
}

/// Wi-Fi: `bars` (0-3) lit over the full fan dimmed; `crossed`: not connected.
pub fn wifi(p: &Painter, c: Pos2, h: f32, bars: u8, on: Color32, off: Color32, crossed: bool) {
    if crossed {
        return glyph(p, c, h, '\u{EB5E}', on);
    }
    glyph(p, c, h, '\u{E701}', off);
    let lit = match bars {
        0 => '\u{E872}',
        1 => '\u{E873}',
        2 => '\u{E874}',
        _ => '\u{E701}',
    };
    glyph(p, c, h, lit, on);
}

/// An Ethernet connection.
pub fn ethernet(p: &Painter, c: Pos2, h: f32, on: Color32) {
    glyph(p, c, h, '\u{E839}', on);
}

/// The Bluetooth rune.
pub fn bluetooth(p: &Painter, c: Pos2, h: f32, col: Color32) {
    glyph(p, c, h, '\u{E702}', col);
}

/// A speaker with 0-3 waves, or a cross when muted.
pub fn volume(p: &Painter, c: Pos2, h: f32, level: f32, muted: bool, on: Color32, _off: Color32) {
    let ch = if muted {
        '\u{E74F}'
    } else if level <= 0.0 {
        '\u{E992}'
    } else if level < 0.34 {
        '\u{E993}'
    } else if level < 0.67 {
        '\u{E994}'
    } else {
        '\u{E995}'
    };
    glyph(p, c, h, ch, on);
}

/// A battery filled to `percent`, with a bolt when charging.
pub fn battery(p: &Painter, c: Pos2, h: f32, percent: u8, charging: bool, on: Color32) {
    let tenth = (percent.min(100) as u32 + 5) / 10;
    let base = if charging { 0xEBAB } else { 0xEBA0 };
    let col = if percent <= 15 && !charging { Color32::from_rgb(232, 72, 72) } else { on };
    glyph(p, c, h, char::from_u32(base + tenth).unwrap_or('\u{EBA0}'), col);
}

/// A controller with its battery level as four bars (red when low); wired
/// and unknown show the controller alone.
pub fn pad_battery(p: &Painter, c: Pos2, h: f32, b: &crate::padbat::PadBat, on: Color32, faint: Color32) {
    use crate::padbat::Charge;
    let col = if b.low() { Color32::from_rgb(232, 72, 72) } else { on };
    glyph(p, c - Vec2::new(0.0, h * 0.08), h * 0.9, '\u{E7FC}', col);
    if let Charge::Level(l) = b.charge {
        let (w, gap) = (h * 0.14, h * 0.06);
        let total = 4.0 * w + 3.0 * gap;
        for i in 0..4u8 {
            let x = c.x - total / 2.0 + i as f32 * (w + gap);
            let lit = i <= l;
            p.rect_filled(eframe::egui::Rect::from_min_size(Pos2::new(x, c.y + h * 0.4), Vec2::new(w, h * 0.1)), 1.0, if lit { col } else { faint });
        }
    }
}

// ----- Files view -----

fn sw(h: f32) -> f32 {
    (h * 0.08).max(1.5)
}

/// A folder.
pub fn folder(p: &Painter, c: Pos2, h: f32) {
    let col = Color32::from_rgb(240, 196, 92);
    let back = eframe::egui::Rect::from_min_max(c + Vec2::new(-0.5 * h, -0.34 * h), c + Vec2::new(0.5 * h, 0.36 * h));
    p.rect_filled(eframe::egui::Rect::from_min_max(back.min, back.min + Vec2::new(0.42 * h, 0.16 * h)), 2.0, Color32::from_rgb(214, 166, 64));
    p.rect_filled(eframe::egui::Rect::from_min_max(back.min + Vec2::new(0.0, 0.1 * h), back.max), 3.0, col);
}

/// A page with its extension on it, coloured by kind.
pub fn file(p: &Painter, c: Pos2, h: f32, ext: &str) {
    let e = ext.to_ascii_lowercase();
    let col = match e.as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "heic" | "tif" | "tiff" | "svg" | "ico" => Color32::from_rgb(96, 166, 240),
        "mp4" | "mkv" | "avi" | "mov" | "wmv" | "webm" | "m4v" => Color32::from_rgb(170, 120, 240),
        "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" | "wma" => Color32::from_rgb(236, 110, 170),
        "zip" | "7z" | "rar" | "tar" | "gz" | "iso" => Color32::from_rgb(240, 150, 70),
        "exe" | "msi" | "bat" | "cmd" | "lnk" | "appx" | "msix" => Color32::from_rgb(92, 196, 120),
        "pdf" => Color32::from_rgb(232, 80, 80),
        _ => Color32::from_gray(200),
    };
    let w = 0.38 * h;
    let fold = 0.18 * h;
    let (l, r, t, b) = (c.x - w, c.x + w, c.y - 0.48 * h, c.y + 0.48 * h);
    let outline = vec![Pos2::new(l, t), Pos2::new(r - fold, t), Pos2::new(r, t + fold), Pos2::new(r, b), Pos2::new(l, b), Pos2::new(l, t)];
    p.add(Shape::line(outline, Stroke::new(sw(h), col)));
    p.add(Shape::line(vec![Pos2::new(r - fold, t), Pos2::new(r - fold, t + fold), Pos2::new(r, t + fold)], Stroke::new(sw(h), col)));
    if !e.is_empty() && e.len() <= 4 {
        let font = eframe::egui::FontId::new(0.26 * h, eframe::egui::FontFamily::Name(crate::BOLD.into()));
        p.text(c + Vec2::new(0.0, 0.16 * h), eframe::egui::Align2::CENTER_CENTER, e.to_uppercase(), font, col);
    }
}

/// Icons for the places column.
pub fn place(p: &Painter, c: Pos2, h: f32, name: &str, col: Color32) {
    let ch = match name {
        "Home" => '\u{E80F}',
        "Desktop" => '\u{E7F4}',
        "Documents" => '\u{E8A5}',
        "Downloads" => '\u{E896}',
        "Pictures" => '\u{E91B}',
        "Music" => '\u{EC4F}',
        "Videos" => '\u{E8B2}',
        "Screenshots" => '\u{E722}',
        _ => '\u{EDA2}',
    };
    glyph(p, c, h, ch, col);
}
