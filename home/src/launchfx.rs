//! The launch animation: played full screen when a game starts, until the
//! game's window takes over (or for a moment, as a preview from Settings).

use crate::theme;
use eframe::egui::{self, Align2, Color32, FontFamily, FontId, Painter, Pos2, Rect, Shape, Stroke, TextureHandle, Vec2};
use std::time::{Duration, Instant};

/// The styles, as Settings shows them (0 = off).
pub const STYLES: [&str; 4] = ["Off", "Zoom", "Sweep", "Fade"];

pub struct Fx {
    pub style: u8,
    pub appid: u32,
    pub name: String,
    /// The game's tile when it was picked (Zoom grows from it).
    pub from: Rect,
    pub start: Instant,
    /// A preview from Settings: ends by itself.
    pub preview: bool,
    /// Frames drawn so far (for the log).
    pub frames: u32,
}

impl Fx {
    pub fn secs(&self) -> f32 {
        self.start.elapsed().as_secs_f32()
    }

    /// The opening part is over (a button press may end it after this).
    pub fn settled(&self) -> bool {
        self.secs() > 1.2
    }

    /// Time to end by itself: a preview after a few seconds. A real launch
    /// ends when the game is up (launchwatch.rs); this is only a backstop.
    pub fn expired(&self) -> bool {
        self.start.elapsed() > if self.preview { Duration::from_millis(3200) } else { crate::launchwatch::TIMEOUT + Duration::from_secs(5) }
    }
}

fn clamp01(x: f32) -> f32 {
    x.clamp(0.0, 1.0)
}

/// 0..1 over [a, b] seconds, eased.
fn phase(t: f32, a: f32, b: f32) -> f32 {
    theme::ease_out(clamp01((t - a) / (b - a)))
}

fn lerp_rect(a: Rect, b: Rect, k: f32) -> Rect {
    Rect::from_min_max(a.min + (b.min - a.min) * k, a.max + (b.max - a.max) * k)
}

/// Art drawn to fill `r` (cropped), slightly zoomed by `zoom` around its centre.
fn fill(p: &Painter, tex: &TextureHandle, r: Rect, zoom: f32, alpha: f32) {
    let r2 = Rect::from_center_size(r.center(), r.size() * zoom);
    let p = p.with_clip_rect(r.intersect(p.clip_rect()));
    crate::image_cover(&p, tex, r2, Color32::from_white_alpha((255.0 * alpha) as u8));
}

/// The game's logo (or name) centred on `c`, at `scale`, faded by `alpha`.
fn logo(p: &Painter, c: Pos2, s: f32, scale: f32, alpha: f32, tex: Option<&TextureHandle>, name: &str) -> Rect {
    match tex {
        Some(t) => {
            let size = t.resolution_vec2();
            let k = (760.0 * s / size.x).min(300.0 * s / size.y) * scale;
            let r = Rect::from_center_size(c, size * k);
            p.image(t.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::from_white_alpha((255.0 * alpha) as u8));
            r
        }
        None => p.text(c, Align2::CENTER_CENTER, name, FontId::new(72.0 * s * scale, FontFamily::Name(crate::BOLD.into())), Color32::from_white_alpha((255.0 * alpha) as u8)),
    }
}

/// A turning arc, the "starting" sign.
fn spinner(p: &Painter, c: Pos2, r: f32, t: f32, color: Color32, s: f32) {
    let a0 = t * 5.0;
    let span = 1.6 + (t * 2.4).sin() * 0.8;
    let pts: Vec<Pos2> = (0..=32).map(|i| {
        let a = a0 + span * i as f32 / 32.0;
        c + Vec2::new(a.cos(), a.sin()) * r
    }).collect();
    p.circle_stroke(c, r, Stroke::new(3.0 * s, Color32::from_white_alpha(28)));
    p.add(Shape::line(pts, Stroke::new(4.0 * s, color)));
}

/// Under the logo: the spinner and "Starting <game>".
fn starting(p: &Painter, fx: &Fx, at: Pos2, s: f32, t: f32, alpha: f32, accent: Color32) {
    if alpha <= 0.0 {
        return;
    }
    let col = Color32::from_white_alpha((230.0 * alpha) as u8);
    spinner(p, at + Vec2::new(0.0, 22.0 * s), 18.0 * s, t, accent.gamma_multiply(alpha), s);
    let text = if fx.preview { format!("Preview \u{00B7} {}", STYLES[fx.style as usize % STYLES.len()]) } else { format!("Starting {}", fx.name) };
    p.text(at + Vec2::new(0.0, 80.0 * s), Align2::CENTER_CENTER, text, FontId::proportional(28.0 * s), col);
}

/// Draw the animation over the whole `screen`.
#[allow(clippy::too_many_arguments)]
pub fn draw(p: &Painter, screen: Rect, s: f32, fx: &Fx, hero: Option<&TextureHandle>, cover: Option<&TextureHandle>, logo_tex: Option<&TextureHandle>, accent: Color32) {
    let t = fx.secs();
    // A preview fades out at its end.
    let out = if fx.preview { 1.0 - phase(t, 2.7, 3.2) } else { 1.0 };
    let p = &{
        let mut p = p.clone();
        p.set_opacity(out);
        p
    };
    let centre = screen.center() - Vec2::new(0.0, 40.0 * s);
    let zoom = 1.0 + 0.06 * clamp01(t / 6.0);
    let shade = |p: &Painter| {
        // Darker towards the middle-bottom, so the logo and text stand out.
        p.rect_filled(screen, 0.0, Color32::from_black_alpha(120));
        crate::vgradient(p, Rect::from_min_max(Pos2::new(screen.left(), screen.center().y), screen.max), Color32::TRANSPARENT, Color32::from_black_alpha(230));
    };
    match fx.style {
        // Zoom: the tile grows to fill the screen, the art comes in behind the logo.
        1 => {
            p.rect_filled(screen, 0.0, Color32::from_black_alpha((255.0 * phase(t, 0.0, 0.35)) as u8));
            let k = theme::ease_out(clamp01(t / 0.55));
            let r = lerp_rect(fx.from, screen, k);
            let art_in = phase(t, 0.3, 0.9);
            if let Some(c) = cover.filter(|_| art_in < 1.0) {
                let rounded = 12.0 * s * (1.0 - k);
                let pc = p.with_clip_rect(r);
                crate::image_cover(&pc, c, r, Color32::from_white_alpha((255.0 * (1.0 - art_in)) as u8));
                if rounded > 0.5 {
                    p.rect_stroke(r, rounded, Stroke::new(3.0 * s * (1.0 - k), accent), egui::StrokeKind::Outside);
                }
            }
            if let Some(h) = hero {
                fill(p, h, r, zoom, art_in);
            }
            if art_in > 0.0 {
                let pa = {
                    let mut pa = p.clone();
                    pa.set_opacity(out * art_in);
                    pa
                };
                shade(&pa);
            }
            let la = phase(t, 0.7, 1.2);
            let lr = logo(p, centre, s, 0.85 + 0.15 * la, la, logo_tex, &fx.name);
            starting(p, fx, Pos2::new(centre.x, lr.bottom() + 30.0 * s), s, t, phase(t, 1.0, 1.4), accent);
        }
        // Sweep: a band of the accent colour crosses the screen and leaves the art behind it.
        2 => {
            p.rect_filled(screen, 0.0, Color32::from_black_alpha((235.0 * phase(t, 0.0, 0.25)) as u8));
            let k = clamp01(t / 0.7);
            let k = k * k * (3.0 - 2.0 * k);
            let w = screen.width();
            let edge = screen.left() - 0.3 * w + k * 1.6 * w;
            let slant = 0.25 * screen.height();
            if let Some(h) = hero {
                let shown = Rect::from_min_max(screen.min, Pos2::new(edge.min(screen.right()), screen.bottom()));
                if shown.width() > 0.0 {
                    let ph = p.with_clip_rect(shown);
                    fill(&ph, h, screen, zoom, 1.0);
                    shade(&ph);
                }
            } else {
                shade(p);
            }
            if k < 1.0 {
                let band = 0.12 * w;
                let poly = vec![
                    Pos2::new(edge - band, screen.bottom()),
                    Pos2::new(edge - band + slant, screen.top()),
                    Pos2::new(edge + slant, screen.top()),
                    Pos2::new(edge, screen.bottom()),
                ];
                p.add(Shape::convex_polygon(poly, accent.gamma_multiply(0.85), Stroke::NONE));
                let glow = vec![
                    Pos2::new(edge, screen.bottom()),
                    Pos2::new(edge + slant, screen.top()),
                    Pos2::new(edge + slant + band * 0.5, screen.top()),
                    Pos2::new(edge + band * 0.5, screen.bottom()),
                ];
                p.add(Shape::convex_polygon(glow, accent.gamma_multiply(0.3), Stroke::NONE));
            }
            let la = phase(t, 0.55, 1.1);
            let lr = logo(p, centre + Vec2::new(0.0, 40.0 * s * (1.0 - la)), s, 1.0, la, logo_tex, &fx.name);
            starting(p, fx, Pos2::new(centre.x, lr.bottom() + 30.0 * s), s, t, phase(t, 0.9, 1.3), accent);
        }
        // Fade: quietly to dark, the logo, a thin line along the bottom.
        _ => {
            p.rect_filled(screen, 0.0, Color32::from_black_alpha((255.0 * phase(t, 0.0, 0.5)) as u8));
            if let Some(h) = hero {
                fill(p, h, screen, zoom, 0.35 * phase(t, 0.3, 1.2));
            }
            let la = phase(t, 0.35, 0.9);
            let lr = logo(p, centre, s, 1.0, la, logo_tex, &fx.name);
            let ta = phase(t, 0.8, 1.2);
            let text = if fx.preview { format!("Preview \u{00B7} {}", STYLES[fx.style as usize % STYLES.len()]) } else { format!("Starting {}", fx.name) };
            p.text(Pos2::new(centre.x, lr.bottom() + 70.0 * s), Align2::CENTER_CENTER, text, FontId::proportional(28.0 * s), Color32::from_white_alpha((220.0 * ta) as u8));
            // An endless line moving along the bottom.
            let y = screen.bottom() - 6.0 * s;
            let w = screen.width() * 0.25;
            let x = screen.left() - w + ((t * 0.6).fract()) * (screen.width() + w);
            p.rect_filled(Rect::from_min_max(Pos2::new(x, y - 3.0 * s), Pos2::new(x + w, y + 3.0 * s)), 3.0 * s, accent.gamma_multiply(ta));
        }
    }
}
