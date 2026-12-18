//! The same splash hearth.exe's cover draws, shown for the home screen's
//! first frames and faded out once the library and the first artwork are in.
//! Hearth lifts its cover the moment this window appears, so the handover
//! can't be seen: both draw the shapes in src/splashgeo.rs, on the same clock.

use eframe::egui::{Align2, Color32, CornerRadius, FontFamily, FontId, Painter, Pos2, Rect, Shape, Stroke};

#[path = "../../src/splashgeo.rs"]
mod geo;
pub use geo::STYLES;

pub const LIGHT: &str = "light";
pub const BG: Color32 = Color32::from_rgb(geo::BG.0, geo::BG.1, geo::BG.2);

/// The style saved in Settings (`splash=` in home.ini).
pub fn saved_style(ini: &str) -> u8 {
    geo::style_from_ini(ini)
}

/// System ticks: the clock hearth.exe's cover animates by.
fn now_ms() -> u64 {
    unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() }
}

/// Draw the splash in `style` over `screen` at `opacity` (1 = fully covering).
pub fn draw(p: &Painter, screen: Rect, opacity: f32, style: u8) {
    if opacity <= 0.0 {
        return;
    }
    let a = opacity.clamp(0.0, 1.0);
    p.rect_filled(screen, CornerRadius::ZERO, BG.gamma_multiply(a));
    let c = |rgb: geo::Rgb| Color32::from_rgb(rgb.0, rgb.1, rgb.2).gamma_multiply(a);
    let h = screen.height();
    for prim in geo::scene(style, screen.left(), screen.top(), screen.width(), h, now_ms()) {
        match prim {
            geo::Prim::Disc { x, y, r, rgb } => {
                p.circle_filled(Pos2::new(x, y), r, c(rgb));
            }
            geo::Prim::Line { pts, w, rgb } => {
                p.add(Shape::line(pts.into_iter().map(|(x, y)| Pos2::new(x, y)).collect(), Stroke::new(w, c(rgb))));
            }
            geo::Prim::Bar { x0, y0, x1, y1, rgb } => {
                p.rect_filled(Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1.max(x0), y1)), CornerRadius::ZERO, c(rgb));
            }
            geo::Prim::Text { x, y, rgb, clip } => {
                let painter = match clip {
                    Some((l, r)) => p.with_clip_rect(Rect::from_min_max(Pos2::new(l, screen.top()), Pos2::new(r, screen.bottom()))),
                    None => p.clone(),
                };
                painter.text(Pos2::new(x, y), Align2::CENTER_CENTER, "Hearth", FontId::new(geo::TEXT_H * h, FontFamily::Name(LIGHT.into())), c(rgb));
            }
        }
    }
}
