//! Background image loading: decode + downscale off the UI thread, upload as
//! egui textures. Large hero images are kept only for the last few games viewed.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};

use eframe::egui::{self, Color32, ColorImage, TextureHandle, TextureOptions};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    Header,
    Hero,
    Logo,
    /// Portrait cover in the library grid.
    Cover,
    /// An achievement icon on the game card (its index in the list).
    Icon(u16),
}

impl Kind {
    /// Largest size we keep, in pixels (art is downscaled to fit).
    fn max_size(self) -> (u32, u32) {
        match self {
            Kind::Header => (640, 300),
            Kind::Hero => (1920, 1080),
            Kind::Logo => (800, 400),
            Kind::Cover => (300, 450),
            Kind::Icon(_) => (96, 96),
        }
    }
}

type Key = (u32, Kind);

struct Request {
    key: Key,
    path: PathBuf,
}

struct Loaded {
    key: Key,
    image: Option<ColorImage>,
}

enum Slot {
    Pending,
    Ready(TextureHandle),
    Missing,
}

pub struct Art {
    tx: Sender<Request>,
    rx: Receiver<Loaded>,
    slots: HashMap<Key, Slot>,
    heroes: VecDeque<u32>,
    /// Each game's colour, measured from its cover (or wide art).
    colours: HashMap<u32, Color32>,
}

const MAX_HEROES: usize = 4;

impl Art {
    pub fn new(ctx: &egui::Context) -> Art {
        let (tx, req_rx) = channel::<Request>();
        let (done_tx, rx) = channel::<Loaded>();
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("art".into())
            .spawn(move || {
                while let Ok(r) = req_rx.recv() {
                    let image = decode(&r.path, r.key.1.max_size());
                    if done_tx.send(Loaded { key: r.key, image }).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            })
            .expect("art thread");
        Art { tx, rx, slots: HashMap::new(), heroes: VecDeque::new(), colours: HashMap::new() }
    }

    /// Upload finished images. Call once per frame.
    pub fn pump(&mut self, ctx: &egui::Context) {
        while let Ok(l) = self.rx.try_recv() {
            let slot = match l.image {
                Some(img) => {
                    // The cover decides a game's colour; other art only until it loads.
                    let (appid, kind) = l.key;
                    if matches!(kind, Kind::Cover | Kind::Hero | Kind::Header) && (kind == Kind::Cover || !self.colours.contains_key(&appid)) {
                        if let Some(c) = vivid(&img) {
                            self.colours.insert(appid, c);
                        }
                    }
                    let name = format!("{}-{:?}", l.key.0, l.key.1);
                    Slot::Ready(ctx.load_texture(name, img, TextureOptions::LINEAR))
                }
                None => Slot::Missing,
            };
            self.slots.insert(l.key, slot);
        }
    }

    /// Drop every picture (they load again when next drawn); colours are kept.
    pub fn clear(&mut self) {
        self.slots.clear();
        self.heroes.clear();
    }

    /// The game's colour, once some of its art has loaded.
    pub fn colour(&self, appid: u32) -> Option<Color32> {
        self.colours.get(&appid).copied()
    }

    /// The texture for this art, if loaded; queues loading otherwise.
    pub fn get(&mut self, appid: u32, kind: Kind, path: Option<&PathBuf>) -> Option<TextureHandle> {
        let key = (appid, kind);
        match self.slots.get(&key) {
            Some(Slot::Ready(t)) => return Some(t.clone()),
            Some(Slot::Pending) | Some(Slot::Missing) => return None,
            None => {}
        }
        let Some(path) = path else {
            self.slots.insert(key, Slot::Missing);
            return None;
        };
        if kind == Kind::Hero {
            self.heroes.retain(|a| *a != appid);
            self.heroes.push_back(appid);
            while self.heroes.len() > MAX_HEROES {
                if let Some(old) = self.heroes.pop_front() {
                    self.slots.remove(&(old, Kind::Hero)); // frees the GPU texture
                }
            }
        }
        self.slots.insert(key, Slot::Pending);
        let _ = self.tx.send(Request { key, path: path.clone() });
        None
    }
}

fn decode(path: &PathBuf, (mw, mh): (u32, u32)) -> Option<ColorImage> {
    // By content, not extension: GOG serves some covers as WebP.
    let img = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?;
    let img = if img.width() > mw || img.height() > mh {
        img.resize(mw, mh, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}

/// The art's most prominent vivid colour, made bright enough to use as the
/// accent: hues weighted by saturation and brightness, the strongest hue range
/// averaged. None for grey or very dark art.
pub fn vivid(img: &ColorImage) -> Option<Color32> {
    const BINS: usize = 36;
    let mut weight = [0f32; BINS];
    let mut sum = [[0f32; 3]; BINS];
    let step = (img.pixels().len() / 8000).max(1);
    let mut total = 0f32;
    for px in img.pixels().iter().step_by(step) {
        let (r, g, b) = (px.r() as f32 / 255.0, px.g() as f32 / 255.0, px.b() as f32 / 255.0);
        let (h, s, v) = hsv(r, g, b);
        if v < 0.25 || s < 0.25 {
            continue;
        }
        let w = s * s * v;
        let i = ((h / 360.0) * BINS as f32) as usize % BINS;
        weight[i] += w;
        sum[i][0] += r * w;
        sum[i][1] += g * w;
        sum[i][2] += b * w;
        total += w;
    }
    let n = img.pixels().len().div_ceil(step) as f32;
    if total < n * 0.02 {
        return None; // hardly any colour
    }
    // The strongest range of three neighbouring bins.
    let best = (0..BINS).max_by(|a, b| {
        let around = |i: usize| weight[(i + BINS - 1) % BINS] + weight[i] + weight[(i + 1) % BINS];
        around(*a).total_cmp(&around(*b))
    })?;
    let (mut c, mut w) = ([0f32; 3], 0f32);
    for i in [(best + BINS - 1) % BINS, best, (best + 1) % BINS] {
        for k in 0..3 {
            c[k] += sum[i][k];
        }
        w += weight[i];
    }
    let (h, s, _) = hsv(c[0] / w, c[1] / w, c[2] / w);
    let (r, g, b) = rgb(h, s.clamp(0.55, 0.85), 1.0);
    Some(Color32::from_rgb((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8))
}

fn hsv(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d <= f32::EPSILON {
        0.0
    } else if max == r {
        60.0 * (((g - b) / d).rem_euclid(6.0))
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    (h, if max <= 0.0 { 0.0 } else { d / max }, max)
}

fn rgb(h: f32, s: f32, v: f32) -> (f32, f32, f32) {
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match (h / 60.0) as u32 % 6 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    (r + m, g + m, b + m)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(colours: &[(Color32, usize)]) -> ColorImage {
        let pixels: Vec<Color32> = colours.iter().flat_map(|(c, n)| std::iter::repeat_n(*c, *n)).collect();
        ColorImage::new([pixels.len(), 1], pixels)
    }

    #[test]
    fn vivid_picks_the_strong_colour() {
        // Mostly dark with a red-orange area: the accent is a bright orange-red.
        let img = image(&[(Color32::from_rgb(10, 10, 12), 7000), (Color32::from_rgb(200, 70, 20), 3000)]);
        let c = vivid(&img).unwrap();
        assert!(c.r() > 240 && c.g() < 140 && c.b() < 90, "{c:?}");
        // Grey art has no colour.
        assert_eq!(vivid(&image(&[(Color32::from_gray(128), 5000)])), None);
        // Blue wins over a little yellow.
        let c = vivid(&image(&[(Color32::from_rgb(30, 60, 200), 4000), (Color32::from_rgb(220, 200, 30), 500)])).unwrap();
        assert!(c.b() > 240 && c.r() < 120, "{c:?}");
    }
}
