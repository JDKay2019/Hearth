//! Hearth's look, shared by every screen: colours, the accent, and the
//! controls drawn the same way everywhere (panels, the selection glow,
//! switches, sliders, section captions, pills).

use std::sync::atomic::{AtomicU32, Ordering};

use eframe::egui::{Align2, Color32, CornerRadius, FontFamily, FontId, Mesh, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};

// ---- Colours ----

/// Behind everything.
pub const BG: Color32 = Color32::from_rgb(11, 12, 17);
/// Panels, the game card, the overlay.
pub const SURFACE: Color32 = Color32::from_rgb(21, 23, 30);
/// Rows and tiles on a panel.
pub const RAISED: Color32 = Color32::from_rgb(30, 33, 42);
/// A raised item under the cursor.
pub const RAISED_HI: Color32 = Color32::from_rgb(42, 46, 58);
/// Hairlines and empty tracks.
pub const LINE: Color32 = Color32::from_rgba_premultiplied(30, 30, 34, 30);

pub const TEXT: Color32 = Color32::from_rgb(242, 242, 245);
/// The height of the top bar's centre line (titles, sections, status, clock), in
/// points at scale 1: the same on every view.
pub const BAR_Y: f32 = 54.0;
/// Space between the screen's sides and what's on it, at scale 1: every view.
pub const MARGIN: f32 = 80.0;

pub const GOOD: Color32 = Color32::from_rgb(70, 200, 120);
pub const BAD: Color32 = Color32::from_rgb(232, 72, 72);
pub const WARN: Color32 = Color32::from_rgb(255, 196, 64);
pub const GOLD: Color32 = Color32::from_rgb(231, 184, 74);

/// Dark ink on light (a white or accent pill).
pub const INK: Color32 = Color32::from_rgb(16, 17, 22);

/// The default accent: ember orange.
pub const EMBER: Color32 = Color32::from_rgb(255, 122, 61);

/// The fixed accents offered in Settings › Interface (besides "From the game").
pub const NAMED: &[(&str, Color32)] = &[
    ("Ember", EMBER),
    ("Ice", Color32::from_rgb(79, 179, 255)),
    ("Mint", Color32::from_rgb(61, 220, 151)),
    ("Violet", Color32::from_rgb(155, 123, 255)),
    ("Rose", Color32::from_rgb(255, 92, 138)),
    ("Gold", Color32::from_rgb(255, 194, 74)),
];

/// A fixed accent by name.
pub fn named(name: &str) -> Option<Color32> {
    NAMED.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, c)| *c)
}

/// Ease out (cubic): quick to start, gentle to land.
pub fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// `a` moved `t` (0–1) of the way to `b`.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

static HIGH_CONTRAST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static REDUCE_MOTION: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Settings › Interface › High contrast: lighter secondary text.
pub fn set_high_contrast(on: bool) {
    HIGH_CONTRAST.store(on, Ordering::Relaxed);
}

pub fn high_contrast() -> bool {
    HIGH_CONTRAST.load(Ordering::Relaxed)
}

/// Settings › Interface › Reduce motion: no sliding or fading, things just change.
pub fn set_reduce_motion(on: bool) {
    REDUCE_MOTION.store(on, Ordering::Relaxed);
}

pub fn reduce_motion() -> bool {
    REDUCE_MOTION.load(Ordering::Relaxed)
}

/// An animation length: nothing when motion is reduced.
pub fn dur(secs: f32) -> f32 {
    if reduce_motion() { 0.0 } else { secs }
}

/// Secondary text (ordinary or high contrast).
pub fn text_soft() -> Color32 {
    if high_contrast() { Color32::from_rgb(235, 236, 240) } else { Color32::from_rgb(200, 201, 207) }
}

pub fn text_muted() -> Color32 {
    if high_contrast() { Color32::from_rgb(214, 216, 224) } else { Color32::from_rgb(146, 148, 158) }
}

/// Text of something switched off or unavailable: still readable in high contrast.
pub fn text_off() -> Color32 {
    if high_contrast() { Color32::from_rgb(168, 170, 180) } else { Color32::from_rgb(98, 100, 110) }
}

static ACCENT: AtomicU32 = AtomicU32::new(0xFF7A3D);

/// The accent colour: the selection, switches, sliders, the active tab.
pub fn accent() -> Color32 {
    let v = ACCENT.load(Ordering::Relaxed);
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

pub fn set_accent(c: Color32) {
    ACCENT.store(((c.r() as u32) << 16) | ((c.g() as u32) << 8) | c.b() as u32, Ordering::Relaxed);
}

/// Text that reads on the accent (dark on light accents, white on dark ones).
pub fn on_accent() -> Color32 {
    // WCAG contrast: whichever of dark ink and white stands out more.
    let lin = |v: u8| {
        let c = v as f32 / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    let a = accent();
    let l = 0.2126 * lin(a.r()) + 0.7152 * lin(a.g()) + 0.0722 * lin(a.b());
    let ink = 0.2126 * lin(INK.r()) + 0.7152 * lin(INK.g()) + 0.0722 * lin(INK.b());
    if (l + 0.05) / (ink + 0.05) >= 1.05 / (l + 0.05) {
        INK
    } else {
        Color32::WHITE
    }
}

/// `c` at `alpha` (0–1).
pub fn fade(c: Color32, alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (alpha.clamp(0.0, 1.0) * 255.0) as u8)
}

// ---- Sizes ----

pub fn radius(px: f32) -> CornerRadius {
    CornerRadius::same(px.round().clamp(0.0, 255.0) as u8)
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(crate::BOLD.into()))
}

// ---- Controls ----

/// A panel: a slightly lighter top fading into the surface, with a hairline
/// along the top edge. `r` in pixels, `round` the corner radius.
pub fn panel(p: &Painter, r: Rect, round: f32) {
    p.rect_filled(r, radius(round), SURFACE);
    if round <= 0.5 {
        let top = mix(Color32::from_rgb(28, 31, 40), accent(), 0.10);
        let mut m = Mesh::default();
        m.colored_vertex(r.left_top(), top);
        m.colored_vertex(r.right_top(), top);
        m.colored_vertex(Pos2::new(r.right(), r.top() + r.height() * 0.45), SURFACE);
        m.colored_vertex(Pos2::new(r.left(), r.top() + r.height() * 0.45), SURFACE);
        m.add_triangle(0, 1, 2);
        m.add_triangle(0, 2, 3);
        p.add(m);
    }
}

/// The side panel's inner edge (menus on the right, the overlay on the left).
pub fn edge(p: &Painter, x: f32, top: f32, bottom: f32, s: f32) {
    p.line_segment([Pos2::new(x, top), Pos2::new(x, bottom)], Stroke::new(1.0 * s.max(1.0), Color32::from_rgba_premultiplied(40, 40, 46, 40)));
}

/// A soft glow around `r` in the accent (several widening, fading outlines).
pub fn glow(p: &Painter, r: Rect, round: f32, s: f32, strength: f32) {
    let a = accent();
    for k in 1..=5 {
        let grow = k as f32 * 3.0 * s;
        let alpha = strength * 0.22 / k as f32;
        p.rect_stroke(r.expand(grow), radius(round + grow), Stroke::new(3.0 * s, fade(a, alpha)), StrokeKind::Outside);
    }
}

/// A soft drop shadow under `r`: a few widening, fading fills, offset down.
pub fn shadow(p: &Painter, r: Rect, round: f32, s: f32, strength: f32) {
    for k in 1..=4 {
        let grow = k as f32 * 3.5 * s;
        let a = (strength * 26.0 / k as f32) as u8;
        p.rect_filled(r.expand(grow).translate(Vec2::new(0.0, 5.0 * s)), radius(round + grow), Color32::from_black_alpha(a));
    }
}

/// An unselected row or tile: a quiet raised card with a hairline top light, so
/// options read as separate things.
pub fn row(p: &Painter, r: Rect, round: f32, s: f32) {
    p.rect_filled(r, radius(round), fade(RAISED, 0.62));
    p.rect_stroke(r, radius(round), Stroke::new(1.0 * s.max(1.0), Color32::from_white_alpha(9)), StrokeKind::Inside);
    p.line_segment(
        [Pos2::new(r.left() + round, r.top() + 0.5), Pos2::new(r.right() - round, r.top() + 0.5)],
        Stroke::new(1.0 * s.max(1.0), Color32::from_white_alpha(14)),
    );
}

/// A hairline divider across `x0..x1` at height `y`, fading out at both ends.
pub fn divider(p: &Painter, x0: f32, x1: f32, y: f32, s: f32) {
    let h = 1.0 * s.max(1.0);
    let mid = (x0 + x1) / 2.0;
    let (edge, c) = (Color32::from_white_alpha(0), Color32::from_white_alpha(22));
    for (a, b, l, r) in [(x0, mid, edge, c), (mid, x1, c, edge)] {
        let mut m = Mesh::default();
        m.colored_vertex(Pos2::new(a, y), l);
        m.colored_vertex(Pos2::new(b, y), r);
        m.colored_vertex(Pos2::new(b, y + h), r);
        m.colored_vertex(Pos2::new(a, y + h), l);
        m.add_triangle(0, 1, 2);
        m.add_triangle(0, 2, 3);
        p.add(m);
    }
}

/// The selected row or tile: a drop shadow, an accent-tinted lit fill, a bright
/// accent outline, a top highlight and a wider glow.
pub fn selection(p: &Painter, r: Rect, round: f32, s: f32) {
    shadow(p, r, round, s, 1.0);
    glow(p, r, round, s, 1.25);
    p.rect_filled(r, radius(round), RAISED_HI);
    p.rect_filled(r, radius(round), fade(accent(), 0.16));
    let mut m = Mesh::default();
    let (top, bot) = (Color32::from_white_alpha(18), Color32::from_white_alpha(0));
    let hl = Rect::from_min_size(r.min + Vec2::splat(2.0 * s), Vec2::new(r.width() - 4.0 * s, r.height() * 0.5));
    m.colored_vertex(hl.left_top(), top);
    m.colored_vertex(hl.right_top(), top);
    m.colored_vertex(hl.right_bottom(), bot);
    m.colored_vertex(hl.left_bottom(), bot);
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(m);
    p.rect_stroke(r, radius(round), Stroke::new(2.5 * s, accent()), StrokeKind::Inside);
}

/// An on / off switch, its right end at `right_center`.
pub fn switch(p: &Painter, right_center: Pos2, on: bool, s: f32, enabled: bool) {
    let (w, h) = (56.0 * s, 30.0 * s);
    let track = Rect::from_min_size(Pos2::new(right_center.x - w, right_center.y - h / 2.0), Vec2::new(w, h));
    let fill = match (enabled, on) {
        (false, _) => Color32::from_gray(48),
        (true, true) => accent(),
        (true, false) => Color32::from_gray(62),
    };
    p.rect_filled(track, radius(h / 2.0), fill);
    let knob_x = if on { track.right() - h / 2.0 } else { track.left() + h / 2.0 };
    let knob = if enabled { Color32::WHITE } else { Color32::from_gray(120) };
    p.circle_filled(Pos2::new(knob_x, track.center().y), h / 2.0 - 4.0 * s, knob);
}

/// A slider: a thin track filled to `frac`, in the accent when `active`.
pub fn slider(p: &Painter, track: Rect, frac: f32, active: bool, s: f32) {
    let h = track.height();
    p.rect_filled(track, radius(h / 2.0), Color32::from_gray(58));
    let fill = Rect::from_min_size(track.min, Vec2::new(track.width() * frac.clamp(0.0, 1.0), h));
    p.rect_filled(fill, radius(h / 2.0), if active { accent() } else { Color32::from_gray(170) });
    if active {
        p.circle_filled(Pos2::new(fill.right(), track.center().y), h * 1.6 + 1.0 * s, Color32::WHITE);
    }
}

/// A section caption ("FRAME RATE") at `pos` (left, centre).
pub fn caption(p: &Painter, pos: Pos2, text: &str, s: f32) -> Rect {
    p.text(pos, Align2::LEFT_CENTER, text, FontId::proportional(24.0 * s), text_muted())
}

/// Capitals spread a little (egui has no letter spacing): thin spaces between letters.
pub fn spaced(t: &str) -> String {
    let mut out = String::with_capacity(t.len() * 3);
    let mut prev = ' ';
    for c in t.chars() {
        if prev != ' ' && c != ' ' {
            out.push('\u{200A}');
        }
        out.push(c);
        prev = c;
    }
    out
}

#[allow(dead_code)] // for the rarity and status pills (part 2)
/// A rounded pill with text, its left centre at `pos`. Returns its rect.
pub fn pill(p: &Painter, pos: Pos2, text: &str, font: FontId, fg: Color32, bg: Color32, s: f32) -> Rect {
    let g = p.layout_no_wrap(text.to_string(), font, fg);
    let r = Rect::from_min_size(Pos2::new(pos.x, pos.y - g.size().y / 2.0 - 5.0 * s), g.size() + Vec2::new(24.0 * s, 10.0 * s));
    p.rect_filled(r, radius(r.height() / 2.0), bg);
    p.galley(r.min + Vec2::new(12.0 * s, 5.0 * s), g, fg);
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accent_round_trips_and_contrasts() {
        set_accent(Color32::from_rgb(10, 200, 30));
        assert_eq!(accent(), Color32::from_rgb(10, 200, 30));
        assert_eq!(on_accent(), INK);
        set_accent(Color32::from_rgb(40, 30, 120));
        assert_eq!(on_accent(), Color32::WHITE);
        set_accent(EMBER);
        assert_eq!(on_accent(), INK); // dark text on the ember orange
        assert_eq!(spaced("AB C"), "A\u{200A}B C");
    }
}

#[cfg(test)]
mod access_tests {
    use super::*;

    fn lum(c: Color32) -> f32 {
        let f = |v: u8| {
            let v = v as f32 / 255.0;
            if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
    }
    fn ratio(a: Color32, b: Color32) -> f32 {
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn high_contrast_reaches_aaa_on_the_dark_surface_and_motion_switch_works() {
        set_high_contrast(true);
        assert!(ratio(text_muted(), SURFACE) >= 7.0, "{}", ratio(text_muted(), SURFACE));
        assert!(ratio(text_off(), SURFACE) >= 4.5);
        set_high_contrast(false);
        assert!(ratio(text_muted(), SURFACE) < 7.0);
        set_reduce_motion(true);
        assert_eq!(dur(0.2), 0.0);
        set_reduce_motion(false);
        assert_eq!(dur(0.2), 0.2);
    }
}

/// `Context::animate_*_with_time` that honours Reduce motion.
pub trait Motion {
    fn animate_bool_m(&self, id: eframe::egui::Id, value: bool, secs: f32) -> f32;
    fn animate_value_m(&self, id: eframe::egui::Id, value: f32, secs: f32) -> f32;
}

impl Motion for eframe::egui::Context {
    fn animate_bool_m(&self, id: eframe::egui::Id, value: bool, secs: f32) -> f32 {
        self.animate_bool_with_time(id, value, dur(secs))
    }
    fn animate_value_m(&self, id: eframe::egui::Id, value: f32, secs: f32) -> f32 {
        self.animate_value_with_time(id, value, dur(secs))
    }
}
