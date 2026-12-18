//! The splash screen's styles, as plain shapes: one source for both
//! hearth.exe's cover (GDI, src/cover.rs) and the home screen's first
//! frames (egui, home/src/splash.rs, which includes this file by path), so the
//! handover between the two can't be seen. Times come from the system tick
//! count, which both processes share, so the animation doesn't jump either.

pub const STYLES: [&str; 5] = ["Dots", "Ring", "Sweep", "Glow", "Controller"];
/// Ring unless changed.
pub const DEFAULT: u8 = 1;

pub type Rgb = (u8, u8, u8);
pub const BG: Rgb = (12, 14, 20);
pub const FG: Rgb = (235, 238, 245);
const ACCENT: Rgb = (127, 156, 255);
const GLOW: Rgb = (44, 64, 132);

/// Wordmark em height and centre line, as fractions of the primary monitor's height.
pub const TEXT_H: f32 = 0.055;
const TEXT_Y: f32 = 0.46;
const DOTS_Y: f32 = 0.535;
const DOT_R: f32 = 0.0055;
const DOT_GAP: f32 = 0.024;
const CYCLE_MS: u64 = 1200;

pub enum Prim {
    Disc { x: f32, y: f32, r: f32, rgb: Rgb },
    Line { pts: Vec<(f32, f32)>, w: f32, rgb: Rgb },
    Bar { x0: f32, y0: f32, x1: f32, y1: f32, rgb: Rgb },
    /// The wordmark, centred on (x, y), optionally only between clip.0 and clip.1.
    Text { x: f32, y: f32, rgb: Rgb, clip: Option<(f32, f32)> },
}

pub fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t.clamp(0.0, 1.0)).round() as u8;
    (l(a.0, b.0), l(a.1, b.1), l(a.2, b.2))
}

/// The style saved in home.ini (`splash=N`), or the default.
pub fn style_from_ini(text: &str) -> u8 {
    text.lines()
        .find_map(|l| {
            let (k, v) = l.split_once('=')?;
            (k.trim() == "splash").then(|| v.trim().parse::<u8>().ok()).flatten()
        })
        .filter(|s| (*s as usize) < STYLES.len())
        .unwrap_or(DEFAULT)
}

/// Brightness (0..1) of dot `i` at time `ms`: a soft pulse travelling left to right.
pub fn dot_level(i: usize, ms: u64) -> f32 {
    let phase = ((ms % CYCLE_MS) as f32 / CYCLE_MS as f32 - i as f32 * 0.18).rem_euclid(1.0);
    let x = (phase * 2.0 - 0.5).clamp(0.0, 1.0); // pulse occupies the first ~half of the cycle
    0.22 + 0.78 * (x * std::f32::consts::PI).sin().max(0.0)
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// 0..1 through a cycle of `period` ms.
fn cycle(ms: u64, period: u64) -> f32 {
    (ms % period) as f32 / period as f32
}

/// The shapes for `style` at time `ms` (system ticks), on a primary monitor at
/// (ox, oy) sized pw x ph. Shapes are opaque and in drawing order; the text
/// goes last.
pub fn scene(style: u8, ox: f32, oy: f32, pw: f32, ph: f32, ms: u64) -> Vec<Prim> {
    let h = ph;
    let cx = ox + pw / 2.0;
    let ty = oy + TEXT_Y * h;
    let text = |level: f32| Prim::Text { x: cx, y: ty, rgb: mix(BG, FG, level), clip: None };
    let mut v = Vec::new();
    match style {
        // Ring: a quarter arc turning round a faint track.
        1 => {
            let (cy, r, w) = (oy + 0.555 * h, 0.018 * h, (0.0034 * h).max(2.0));
            v.push(Prim::Line { pts: arc(cx, cy, r, 0.0, 360.0, 48), w, rgb: mix(BG, FG, 0.13) });
            let a0 = cycle(ms, 1100) * 360.0 - 90.0;
            v.push(Prim::Line { pts: arc(cx, cy, r, a0, a0 + 95.0, 16), w, rgb: FG });
            v.push(text(1.0));
        }
        // Sweep: a light band across the name, a thin line filling below it.
        2 => {
            let (y, half, w) = (oy + DOTS_Y * h, 0.11 * h, (0.003 * h).max(2.0));
            v.push(Prim::Bar { x0: cx - half, y0: y - w / 2.0, x1: cx + half, y1: y + w / 2.0, rgb: mix(BG, FG, 0.13) });
            let fill = ease(cycle(ms, 2400));
            v.push(Prim::Bar { x0: cx - half, y0: y - w / 2.0, x1: cx - half + 2.0 * half * fill, y1: y + w / 2.0, rgb: ACCENT });
            v.push(text(0.62));
            let bx = cx - 0.24 * h + 0.48 * h * ease(cycle(ms, 1800));
            let (core, flank) = (0.022 * h, 0.05 * h);
            v.push(Prim::Text { x: cx, y: ty, rgb: mix(BG, FG, 0.8), clip: Some((bx - flank, bx + flank)) });
            v.push(Prim::Text { x: cx, y: ty, rgb: FG, clip: Some((bx - core, bx + core)) });
        }
        // Glow: a soft colour pool behind the name, slowly breathing.
        3 => {
            let b = 0.5 - 0.5 * (cycle(ms, 2600) * std::f32::consts::TAU).cos();
            let (r, level) = (0.17 * h * (0.9 + 0.2 * b), 0.35 + 0.55 * b);
            const RINGS: usize = 24;
            for i in 0..RINGS {
                let f = i as f32 / RINGS as f32; // 0 = outer edge
                v.push(Prim::Disc { x: cx, y: ty, r: r * (1.0 - f), rgb: mix(BG, GLOW, level * f.powf(1.8)) });
            }
            v.push(text(1.0));
        }
        // Controller: its outline draws itself above the name, holds, fades.
        4 => {
            let t = cycle(ms, 2800);
            let drawn = ease(t / 0.55);
            let fade = 1.0 - ease((t - 0.82) / 0.18);
            let s = 0.0027 * h;
            let (x0, y0) = (cx - 35.0 * s, oy + 0.335 * h - 22.0 * s);
            let pts: Vec<(f32, f32)> = controller().into_iter().map(|(x, y)| (x0 + x * s, y0 + y * s)).collect();
            let part = prefix(&pts, drawn);
            if part.len() >= 2 {
                v.push(Prim::Line { pts: part, w: (0.0028 * h).max(2.0), rgb: mix(BG, FG, fade) });
            }
            v.push(text(1.0));
        }
        // Dots: the original three pulsing dots.
        _ => {
            let y = oy + DOTS_Y * h;
            for i in 0..3 {
                let x = cx + (i as f32 - 1.0) * DOT_GAP * h;
                v.push(Prim::Disc { x, y, r: (DOT_R * h).max(2.0), rgb: mix(BG, FG, dot_level(i, ms)) });
            }
            v.push(text(1.0));
        }
    }
    v
}

/// Points on a circle from angle a0 to a1 (degrees, y down, 0 = right).
fn arc(cx: f32, cy: f32, r: f32, a0: f32, a1: f32, n: usize) -> Vec<(f32, f32)> {
    (0..=n)
        .map(|i| {
            let a = (a0 + (a1 - a0) * i as f32 / n as f32).to_radians();
            (cx + r * a.cos(), cy + r * a.sin())
        })
        .collect()
}

/// A controller's outline in a 70 x 44 box.
fn controller() -> Vec<(f32, f32)> {
    let mut p = vec![(16.0, 8.0)];
    p.extend(arc(54.0, 20.0, 12.0, -90.0, 0.0, 12)); // right shoulder
    p.extend(arc(57.0, 32.0, 7.0, -8.0, 120.0, 12)); // right grip
    p.push((47.0, 30.0));
    p.push((23.0, 30.0));
    p.extend(arc(13.0, 32.0, 7.0, 60.0, 188.0, 12)); // left grip
    p.extend(arc(16.0, 20.0, 12.0, 180.0, 270.0, 12)); // left shoulder
    p
}

/// The first `f` (0..1) of a polyline, by length.
fn prefix(pts: &[(f32, f32)], f: f32) -> Vec<(f32, f32)> {
    let seg = |a: (f32, f32), b: (f32, f32)| ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
    let total: f32 = pts.windows(2).map(|w| seg(w[0], w[1])).sum();
    let mut left = total * f.clamp(0.0, 1.0);
    let mut out = vec![pts[0]];
    for w in pts.windows(2) {
        let d = seg(w[0], w[1]);
        if left >= d {
            out.push(w[1]);
            left -= d;
        } else {
            if d > 0.0 && left > 0.0 {
                let k = left / d;
                out.push((w[0].0 + (w[1].0 - w[0].0) * k, w[0].1 + (w[1].1 - w[0].1) * k));
            }
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dots_stay_in_range_and_pulse() {
        let mut lo = f32::MAX;
        let mut hi = f32::MIN;
        for ms in (0..2400).step_by(10) {
            for i in 0..3 {
                let v = dot_level(i, ms);
                assert!((0.0..=1.0).contains(&v));
                lo = lo.min(v);
                hi = hi.max(v);
            }
        }
        assert!(lo < 0.3 && hi > 0.95);
    }

    #[test]
    fn every_style_draws_the_name() {
        for s in 0..STYLES.len() as u8 {
            for ms in (0..6000).step_by(97) {
                let v = scene(s, 0.0, 0.0, 2560.0, 1440.0, ms);
                assert!(v.iter().any(|p| matches!(p, Prim::Text { .. })), "style {s} at {ms}");
            }
        }
    }

    #[test]
    fn style_from_ini_reads_and_falls_back() {
        assert_eq!(style_from_ini("a=1\nsplash=3\n"), 3);
        assert_eq!(style_from_ini("splash = 0"), 0);
        assert_eq!(style_from_ini("splash=9"), DEFAULT);
        assert_eq!(style_from_ini(""), DEFAULT);
    }

    #[test]
    fn prefix_grows_with_f() {
        let pts = controller();
        assert_eq!(prefix(&pts, 0.0).len(), 1);
        assert_eq!(prefix(&pts, 1.0).len(), pts.len());
    }
}
