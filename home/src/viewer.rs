//! Pictures opened from the Files view, full screen in the home screen.
//! Left / Right (or LB / RB) step through the folder's pictures, A shows or
//! hides the details, Y opens the picture in its usual app (to edit it),
//! B goes back to Files.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, TextureHandle, Vec2};

use crate::input::Nav;

/// What the viewer shows itself (the image crate reads these).
const EXTS: &[&str] = &["jpg", "jpeg", "jfif", "png", "gif", "bmp", "webp", "tif", "tiff", "ico"];

pub fn is_picture(p: &Path) -> bool {
    p.extension().is_some_and(|e| EXTS.contains(&e.to_string_lossy().to_lowercase().as_str()))
}

pub enum Out {
    None,
    Close(PathBuf),
    External(PathBuf),
}

type Decoded = (usize, Result<egui::ColorImage, String>, (u32, u32));

pub struct Viewer {
    pub list: Vec<PathBuf>,
    pub index: usize,
    /// The picture on screen: its index, texture and full size.
    tex: Option<(usize, TextureHandle, (u32, u32))>,
    loading: Option<usize>,
    failed: Option<usize>,
    tx: Sender<Decoded>,
    rx: Receiver<Decoded>,
    ctx: egui::Context,
    info: bool,
    changed: Instant,
    /// The screen in pixels: pictures are scaled down to it when read.
    max: (u32, u32),
}

/// Read a picture the right way up, no bigger than `max`.
fn decode(path: &Path, max: (u32, u32)) -> Result<(egui::ColorImage, (u32, u32)), String> {
    use image::ImageDecoder;
    let dec = image::ImageReader::open(path).map_err(|e| e.to_string())?.with_guessed_format().map_err(|e| e.to_string())?.into_decoder().map_err(|e| e.to_string())?;
    let mut dec = dec;
    let orient = dec.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = image::DynamicImage::from_decoder(dec).map_err(|e| e.to_string())?;
    img.apply_orientation(orient);
    let full = (img.width(), img.height());
    if img.width() > max.0 || img.height() > max.1 {
        img = img.resize(max.0, max.1, image::imageops::FilterType::Triangle);
    }
    let rgba = img.to_rgba8();
    Ok((egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw()), full))
}

impl Viewer {
    /// Open `file`, with the other pictures in its folder (sorted as Files lists them) to step through.
    pub fn new(ctx: &egui::Context, file: &Path) -> Viewer {
        let mut list: Vec<PathBuf> = file
            .parent()
            .and_then(|d| std::fs::read_dir(d).ok())
            .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_file() && is_picture(p)).collect())
            .unwrap_or_default();
        list.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default());
        let index = match list.iter().position(|p| p == file) {
            Some(i) => i,
            None => {
                list.insert(0, file.to_path_buf());
                0
            }
        };
        let (tx, rx) = channel();
        Viewer { list, index, tex: None, loading: None, failed: None, tx, rx, ctx: ctx.clone(), info: true, changed: Instant::now(), max: (3840, 2160) }
    }

    pub fn current(&self) -> &Path {
        &self.list[self.index]
    }

    fn step(&mut self, d: i32) {
        let n = self.list.len() as i32;
        if n > 1 {
            self.index = ((self.index as i32 + d).rem_euclid(n)) as usize;
            self.changed = Instant::now();
        }
    }

    pub fn nav(&mut self, n: Nav) -> Out {
        match n {
            Nav::Left | Nav::PrevTab => self.step(-1),
            Nav::Right | Nav::NextTab => self.step(1),
            Nav::Accept => self.info = !self.info,
            Nav::Menu => return Out::External(self.current().to_path_buf()),
            Nav::Back | Nav::Home => return Out::Close(self.current().to_path_buf()),
            _ => {}
        }
        Out::None
    }

    fn pump(&mut self) {
        while let Ok((i, r, full)) = self.rx.try_recv() {
            if self.loading == Some(i) {
                self.loading = None;
            }
            match r {
                Ok(img) => {
                    let t = self.ctx.load_texture(format!("picture:{i}"), img, egui::TextureOptions::LINEAR);
                    self.tex = Some((i, t, full));
                    if self.failed == Some(i) {
                        self.failed = None;
                    }
                }
                Err(e) => {
                    crate::system::log(&format!("viewer: {e}"));
                    self.failed = Some(i);
                }
            }
        }
        let have = self.tex.as_ref().is_some_and(|t| t.0 == self.index);
        if !have && self.loading.is_none() && self.failed != Some(self.index) {
            let i = self.index;
            let path = self.list[i].clone();
            let (tx, ctx, max) = (self.tx.clone(), self.ctx.clone(), self.max);
            self.loading = Some(i);
            std::thread::spawn(move || {
                let (r, full) = match decode(&path, max) {
                    Ok((img, full)) => (Ok(img), full),
                    Err(e) => (Err(e), (0, 0)),
                };
                let _ = tx.send((i, r, full));
                ctx.request_repaint();
            });
        }
    }

    pub fn draw(&mut self, p: &Painter, screen: Rect, s: f32) {
        let ppp = self.ctx.pixels_per_point();
        self.max = ((screen.width() * ppp) as u32, (screen.height() * ppp) as u32);
        self.pump();
        p.rect_filled(screen, CornerRadius::ZERO, Color32::BLACK);
        let gray = |g: u8| Color32::from_gray(g);
        // The last picture stays up while the next one is read: no black flash.
        if let Some((i, t, _)) = &self.tex {
            if *i == self.index || self.failed != Some(self.index) {
                let size = t.resolution_vec2() / ppp;
                let k = (screen.width() / size.x).min(screen.height() / size.y).min(4.0);
                let r = Rect::from_center_size(screen.center(), size * k);
                p.image(t.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            }
        }
        if self.failed == Some(self.index) {
            p.text(screen.center(), Align2::CENTER_CENTER, "This picture can't be shown here", FontId::proportional(30.0 * s), gray(200));
            p.text(screen.center() + Vec2::new(0.0, 44.0 * s), Align2::CENTER_CENTER, "Menu opens it in its usual app", FontId::proportional(22.0 * s), gray(150));
        } else if self.loading == Some(self.index) && self.tex.is_none() {
            p.text(screen.center(), Align2::CENTER_CENTER, "Loading\u{2026}", FontId::proportional(28.0 * s), gray(170));
        }
        // Details along the top: shown with A, and for 3 s after each change.
        let recent = self.changed.elapsed() < Duration::from_secs(3);
        if self.info || recent {
            let top = Rect::from_min_size(screen.min, Vec2::new(screen.width(), 150.0 * s));
            crate::vgradient(p, top, Color32::from_rgba_premultiplied(0, 0, 0, 190), Color32::from_rgba_premultiplied(0, 0, 0, 0));
            let name = self.current().file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            p.text(Pos2::new(screen.left() + 80.0 * s, screen.top() + 54.0 * s), Align2::LEFT_CENTER, name, FontId::proportional(30.0 * s), Color32::WHITE);
            let mut meta = format!("{} of {}", self.index + 1, self.list.len());
            if let Some((i, _, (w, h))) = &self.tex {
                if *i == self.index && *w > 0 {
                    meta += &format!("   \u{00B7}   {w} \u{00D7} {h}");
                }
            }
            if let Ok(md) = std::fs::metadata(self.current()) {
                meta += &format!("   \u{00B7}   {}", crate::files::size_text(md.len()));
            }
            p.text(Pos2::new(screen.left() + 80.0 * s, screen.top() + 94.0 * s), Align2::LEFT_CENTER, meta, FontId::proportional(22.0 * s), gray(190));
            if recent && !self.info {
                self.ctx.request_repaint_after(Duration::from_millis(200));
            }
        }
        if self.loading.is_some() {
            self.ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    /// Whether details are pinned on (for the button hints).
    pub fn showing_info(&self) -> bool {
        self.info
    }
}
