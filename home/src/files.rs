//! The Files view: places on the left (your folders and drives), the
//! folder's contents on the right. D-pad moves, A opens, B goes up a folder,
//! Left goes to the places, Y / Menu shows what can be done with the item.

use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};

use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Id, Painter, Pos2, Rect, Vec2};

use crate::input::Nav;
use crate::{icons, shell};

pub struct Place {
    pub name: String,
    /// Icon name: a known folder's name, or "drive".
    pub icon: &'static str,
    pub path: PathBuf,
    pub space: Option<(u64, u64)>,
}

pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub dir: bool,
    pub size: u64,
    pub modified: String,
}

pub enum Out {
    None,
    Close,
    Open(PathBuf),
    Options,
}

pub struct Files {
    pub places: Vec<Place>,
    pub dir: PathBuf,
    pub entries: Vec<Entry>,
    pub error: Option<String>,
    pub sel: usize,
    place_sel: usize,
    pub on_places: bool,
    pub hidden: bool,
    /// Copied or cut items, and whether they were cut.
    pub clip: Option<(Vec<PathBuf>, bool)>,
    first: usize,
    /// Results of copy / move / delete, run on a worker thread.
    done_tx: Sender<(String, Option<String>)>,
    done_rx: Receiver<(String, Option<String>)>,
    pub busy: bool,
}

pub fn size_text(n: u64) -> String {
    const U: [&str; 5] = ["bytes", "KB", "MB", "GB", "TB"];
    if n < 1024 {
        return format!("{n} bytes");
    }
    let mut v = n as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if v < 10.0 {
        format!("{v:.1} {}", U[i])
    } else {
        format!("{v:.0} {}", U[i])
    }
}

/// Names Windows won't take for a file or folder.
pub fn bad_name(name: &str) -> Option<&'static str> {
    let t = name.trim();
    if t.is_empty() || t == "." || t == ".." {
        Some("Type a name first")
    } else if t.chars().any(|c| "\\/:*?\"<>|".contains(c) || (c as u32) < 32) {
        Some("Names can't contain \\ / : * ? \" < > |")
    } else if t.ends_with('.') {
        Some("Names can't end with a full stop")
    } else {
        None
    }
}

/// Fit text into a width, ending it with "…" if it's too long.
pub fn fit(p: &Painter, text: &str, font: &FontId, max_w: f32) -> String {
    let width = |t: &str| p.layout_no_wrap(t.to_string(), font.clone(), Color32::WHITE).size().x;
    if width(text) <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi + 1) / 2;
        let t: String = chars[..mid].iter().collect::<String>() + "\u{2026}";
        if width(&t) <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    chars[..lo].iter().collect::<String>() + "\u{2026}"
}

impl Files {
    pub fn new() -> Files {
        let (done_tx, done_rx) = channel();
        let mut f = Files {
            places: Vec::new(),
            dir: PathBuf::new(),
            entries: Vec::new(),
            error: None,
            sel: 0,
            place_sel: 0,
            on_places: false,
            hidden: false,
            clip: None,
            first: 0,
            done_tx,
            done_rx,
            busy: false,
        };
        f.load_places();
        if let Some(home) = f.places.first().map(|p| p.path.clone()) {
            f.go(home);
        }
        f
    }

    pub(crate) fn load_places(&mut self) {
        let mut v: Vec<Place> = shell::known_folders()
            .into_iter()
            .map(|(n, path)| Place { name: n.to_string(), icon: n, path, space: None })
            .collect();
        // Our screenshots, next to Pictures (which may be OneDrive's, while
        // these stay on this PC).
        let shots = crate::screenshot::root();
        if shots.is_dir() {
            let at = v.iter().position(|p| p.name == "Pictures").map_or(v.len(), |i| i + 1);
            v.insert(at, Place { name: "Screenshots".into(), icon: "Screenshots", path: shots, space: None });
        }
        v.extend(shell::drives().into_iter().map(|(path, name, free, total)| Place { name, icon: "drive", path, space: Some((free, total)) }));
        self.places = v;
    }

    /// Open a folder (selection at the top).
    pub fn go(&mut self, dir: PathBuf) {
        self.dir = dir;
        self.sel = 0;
        self.first = 0;
        self.reload();
    }

    /// Read the folder again, keeping the selection on the same name if it's still there.
    pub fn reload(&mut self) {
        let keep = self.entries.get(self.sel).map(|e| e.name.clone());
        self.entries.clear();
        self.error = None;
        match std::fs::read_dir(&self.dir) {
            Ok(rd) => {
                for e in rd.flatten() {
                    let Ok(md) = e.metadata() else { continue };
                    // Hidden and system files only when asked for.
                    if !self.hidden && md.file_attributes() & 0x6 != 0 {
                        continue;
                    }
                    self.entries.push(Entry {
                        name: e.file_name().to_string_lossy().into_owned(),
                        path: e.path(),
                        dir: md.is_dir(),
                        size: md.len(),
                        modified: shell::file_time(md.last_write_time()),
                    });
                }
                self.entries.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
            }
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => self.error = Some("You don't have access to this folder".into()),
            Err(_) => self.error = Some("This folder can't be opened".into()),
        }
        if let Some(k) = keep {
            if let Some(i) = self.entries.iter().position(|e| e.name == k) {
                self.sel = i;
            }
        }
        self.sel = self.sel.min(self.entries.len().saturating_sub(1));
    }

    pub fn selected(&self) -> Option<&Entry> {
        if self.on_places {
            None
        } else {
            self.entries.get(self.sel)
        }
    }

    /// The place this folder is in (the deepest one that contains it).
    fn current_place(&self) -> Option<usize> {
        self.places.iter().enumerate().filter(|(_, p)| self.dir.starts_with(&p.path)).max_by_key(|(_, p)| p.path.as_os_str().len()).map(|(i, _)| i)
    }

    fn up(&mut self) {
        let at_place = self.places.iter().any(|p| p.path == self.dir);
        match self.dir.parent() {
            Some(parent) if !at_place => {
                let from = self.dir.file_name().map(|n| n.to_string_lossy().into_owned());
                self.go(parent.to_path_buf());
                if let Some(i) = from.and_then(|n| self.entries.iter().position(|e| e.name == n)) {
                    self.sel = i;
                }
            }
            _ => {
                self.on_places = true;
                self.place_sel = self.current_place().unwrap_or(0);
            }
        }
    }

    pub fn accept(&mut self) -> Out {
        if self.on_places {
            if let Some(p) = self.places.get(self.place_sel) {
                let path = p.path.clone();
                self.go(path);
                self.on_places = false;
            }
            return Out::None;
        }
        match self.entries.get(self.sel) {
            Some(e) if e.dir => {
                let p = e.path.clone();
                self.go(p);
                Out::None
            }
            Some(e) => Out::Open(e.path.clone()),
            None => Out::None,
        }
    }

    pub fn nav(&mut self, n: Nav) -> Out {
        if self.on_places {
            let len = self.places.len();
            match n {
                Nav::Up => self.place_sel = self.place_sel.saturating_sub(1),
                Nav::Down => self.place_sel = (self.place_sel + 1).min(len.saturating_sub(1)),
                Nav::Right | Nav::Accept => return self.accept(),
                Nav::Back | Nav::Home => return Out::Close,
                Nav::Menu => return Out::Options,
                _ => {}
            }
            return Out::None;
        }
        let len = self.entries.len();
        match n {
            Nav::PrevSection | Nav::NextSection => {}
            Nav::X | Nav::Y => {}
            Nav::Up => self.sel = self.sel.saturating_sub(1),
            Nav::Down => self.sel = (self.sel + 1).min(len.saturating_sub(1)),
            Nav::PrevTab => self.sel = self.sel.saturating_sub(10),
            Nav::NextTab => self.sel = (self.sel + 10).min(len.saturating_sub(1)),
            Nav::Left => {
                self.on_places = true;
                self.place_sel = self.current_place().unwrap_or(0);
            }
            Nav::Right => {}
            Nav::Accept => return self.accept(),
            Nav::Back => self.up(),
            Nav::Menu => return Out::Options,
            Nav::Home => return Out::Close,
            Nav::Quick => {}
        }
        Out::None
    }

    /// Run a slow file operation off the UI thread; `take_done` gives its message.
    pub fn run(&mut self, ctx: &egui::Context, what: String, f: impl FnOnce() -> bool + Send + 'static, ok: String, select: Option<String>) {
        self.busy = true;
        let tx = self.done_tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let msg = if f() { ok } else { format!("Couldn't {what}") };
            let _ = tx.send((msg, select));
            ctx.request_repaint();
        });
    }

    /// Finished operations' messages (the folder is re-read).
    pub fn take_done(&mut self) -> Vec<String> {
        let mut v = Vec::new();
        while let Ok((m, select)) = self.done_rx.try_recv() {
            self.busy = false;
            v.push(m);
            self.load_places();
            self.reload();
            if let Some(i) = select.and_then(|n| self.entries.iter().position(|e| e.name == n)) {
                self.sel = i;
            }
        }
        v
    }

    pub fn select_name(&mut self, name: &str) {
        if let Some(i) = self.entries.iter().position(|e| e.name == name) {
            self.sel = i;
            self.on_places = false;
        }
    }

    /// Draw below the header; returns what a mouse click asked for.
    pub fn draw(&mut self, ui: &egui::Ui, p: &Painter, screen: Rect, s: f32, active: bool) -> Out {
        let mut out = Out::None;
        let gray = |g: u8| Color32::from_gray(g);
        let top = screen.top() + 130.0 * s;
        let bottom = screen.bottom() - 120.0 * s;

        // Places.
        let px = screen.left() + 64.0 * s;
        let pw = 380.0 * s;
        let current = self.current_place();
        let mut place_click = None;
        crate::theme::caption(p, Pos2::new(px + 24.0 * s, top + 10.0 * s), "Places", s);
        let mut y = top + 40.0 * s;
        for (i, pl) in self.places.iter().enumerate() {
            if i > 0 && pl.icon == "drive" && self.places[i - 1].icon != "drive" {
                y += 18.0 * s;
            }
            let h = if pl.space.is_some() { 76.0 } else { 58.0 } * s;
            let r = Rect::from_min_size(Pos2::new(px, y), Vec2::new(pw, h - 6.0 * s));
            let focused = active && self.on_places && i == self.place_sel;
            if focused {
                crate::theme::selection(&p, r, 10.0 * s, s);
            } else if Some(i) == current && !self.on_places {
                p.rect_filled(r, CornerRadius::same((8.0 * s) as u8), Color32::from_rgba_premultiplied(20, 20, 20, 20));
            }
            let ink = if focused || Some(i) == current { Color32::WHITE } else { gray(190) };
            let ty = if pl.space.is_some() { r.top() + 24.0 * s } else { r.center().y };
            icons::place(p, Pos2::new(r.left() + 40.0 * s, ty), 26.0 * s, pl.icon, ink);
            let font = FontId::proportional(25.0 * s);
            p.text(Pos2::new(r.left() + 72.0 * s, ty), Align2::LEFT_CENTER, fit(p, &pl.name, &font, pw - 90.0 * s), font, ink);
            if let Some((free, total)) = pl.space {
                let bar = Rect::from_min_size(Pos2::new(r.left() + 72.0 * s, r.top() + 46.0 * s), Vec2::new(pw - 180.0 * s, 6.0 * s));
                p.rect_filled(bar, CornerRadius::same(3), Color32::from_white_alpha(40));
                let used = if total > 0 { 1.0 - free as f32 / total as f32 } else { 0.0 };
                let col = if used > 0.9 { crate::theme::BAD } else { Color32::from_gray(220) };
                p.rect_filled(Rect::from_min_size(bar.min, Vec2::new(bar.width() * used, bar.height())), CornerRadius::same(3), col);
                p.text(Pos2::new(r.right() - 12.0 * s, bar.center().y), Align2::RIGHT_CENTER, format!("{} free", size_text(free)), FontId::proportional(16.0 * s), gray(150));
            }
            if active && crate::mouse_clicked(ui, r, Id::unique(("place", i))) {
                place_click = Some(i);
            }
            y += h;
        }

        if let Some(i) = place_click {
            self.on_places = true;
            self.place_sel = i;
            out = self.accept();
        }

        // The folder.
        let lx = px + pw + 40.0 * s;
        let list = Rect::from_min_max(Pos2::new(lx, top), Pos2::new(screen.right() - 64.0 * s, bottom));
        let crumbs = self.dir.to_string_lossy().trim_end_matches('\\').replace('\\', "  \u{203A}  ");
        let font = FontId::proportional(24.0 * s);
        // Too long: keep the end, which is where you are.
        let mut shown = crumbs.clone();
        while shown.chars().count() > 4 && p.layout_no_wrap(shown.clone(), font.clone(), Color32::WHITE).size().x > list.width() - 40.0 * s {
            shown = shown.chars().skip(4).collect();
        }
        if shown != crumbs {
            shown = format!("\u{2026}{shown}");
        }
        p.text(Pos2::new(list.left() + 20.0 * s, top + 10.0 * s), Align2::LEFT_CENTER, shown, font, gray(220));
        let cols_y = top + 52.0 * s;
        let date_x = list.right() - 210.0 * s;
        let size_x = list.right() - 24.0 * s;
        let small = FontId::proportional(18.0 * s);
        p.text(Pos2::new(list.left() + 84.0 * s, cols_y), Align2::LEFT_CENTER, "Name", small.clone(), gray(130));
        p.text(Pos2::new(date_x - 250.0 * s, cols_y), Align2::LEFT_CENTER, "Modified", small.clone(), gray(130));
        p.text(Pos2::new(size_x, cols_y), Align2::RIGHT_CENTER, "Size", small, gray(130));
        let row_h = 60.0 * s;
        let rows_top = cols_y + 24.0 * s;
        let visible = ((bottom - rows_top) / row_h).floor().max(1.0) as usize;
        if let Some(err) = &self.error {
            p.text(Pos2::new(list.center().x, rows_top + 80.0 * s), Align2::CENTER_CENTER, err, FontId::proportional(26.0 * s), gray(170));
        } else if self.entries.is_empty() {
            p.text(Pos2::new(list.center().x, rows_top + 80.0 * s), Align2::CENTER_CENTER, "This folder is empty", FontId::proportional(26.0 * s), gray(170));
        }
        if self.sel < self.first {
            self.first = self.sel;
        } else if self.sel >= self.first + visible {
            self.first = self.sel + 1 - visible;
        }
        self.first = self.first.min(self.entries.len().saturating_sub(visible));
        let mut clicked = None;
        let name_font = FontId::proportional(25.0 * s);
        let meta_font = FontId::proportional(20.0 * s);
        for (i, e) in self.entries.iter().enumerate().skip(self.first).take(visible) {
            let r = Rect::from_min_size(Pos2::new(list.left(), rows_top + (i - self.first) as f32 * row_h), Vec2::new(list.width(), row_h - 6.0 * s));
            let focused = active && !self.on_places && i == self.sel;
            if focused {
                crate::theme::selection(&p, r, 10.0 * s, s);
            }
            let ic = Pos2::new(r.left() + 46.0 * s, r.center().y);
            if e.dir {
                icons::folder(p, ic, 30.0 * s);
            } else {
                let ext = Path::new(&e.name).extension().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
                icons::file(p, ic, 32.0 * s, &ext);
            }
            let ink = if focused { Color32::WHITE } else { gray(215) };
            let name_w = date_x - 250.0 * s - (r.left() + 84.0 * s) - 20.0 * s;
            p.text(Pos2::new(r.left() + 84.0 * s, r.center().y), Align2::LEFT_CENTER, fit(p, &e.name, &name_font, name_w), name_font.clone(), ink);
            p.text(Pos2::new(date_x - 250.0 * s, r.center().y), Align2::LEFT_CENTER, &e.modified, meta_font.clone(), gray(160));
            if !e.dir {
                p.text(Pos2::new(size_x, r.center().y), Align2::RIGHT_CENTER, size_text(e.size), meta_font.clone(), gray(160));
            }
            if active && crate::mouse_clicked(ui, r, Id::unique(("file", i))) {
                clicked = Some(i);
            }
        }
        if let Some(i) = clicked {
            if i == self.sel && !self.on_places {
                out = self.accept();
            } else {
                self.sel = i;
                self.on_places = false;
            }
        }
        // Scroll position.
        if self.entries.len() > visible {
            let track = Rect::from_min_max(Pos2::new(list.right() + 14.0 * s, rows_top), Pos2::new(list.right() + 18.0 * s, rows_top + visible as f32 * row_h));
            p.rect_filled(track, CornerRadius::same(2), Color32::from_white_alpha(25));
            let n = self.entries.len() as f32;
            let th = (track.height() * visible as f32 / n).max(20.0 * s);
            let ty = track.top() + (track.height() - th) * (self.first as f32 / (n - visible as f32).max(1.0));
            p.rect_filled(Rect::from_min_size(Pos2::new(track.left(), ty), Vec2::new(track.width(), th)), CornerRadius::same(2), gray(180));
        }
        // What's waiting to be pasted.
        let status = if self.busy {
            Some("Working\u{2026}".to_string())
        } else {
            self.clip.as_ref().map(|(v, cut)| {
                let what = if v.len() == 1 { v[0].file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default() } else { format!("{} items", v.len()) };
                format!("{} {what}: choose Paste here in another folder", if *cut { "Moving" } else { "Copying" })
            })
        };
        if let Some(t) = status {
            p.text(Pos2::new(screen.left() + crate::theme::MARGIN * s, screen.bottom() - 60.0 * s), Align2::LEFT_CENTER, t, FontId::proportional(22.0 * s), crate::theme::WARN);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_sizes() {
        assert!(bad_name("a/b").is_some());
        assert!(bad_name("  ").is_some());
        assert!(bad_name("dot.").is_some());
        assert!(bad_name("Holiday photos").is_none());
        assert_eq!(size_text(512), "512 bytes");
        assert_eq!(size_text(1536), "1.5 KB");
        assert_eq!(size_text(250 * 1024 * 1024), "250 MB");
    }
}

/// Files the built-in page view plays or shows (Edge's own viewers).
pub fn web_viewable(p: &Path) -> bool {
    const EXTS: &[&str] = &[
        "mp4", "m4v", "webm", "mov", "mp3", "m4a", "wav", "ogg", "oga", "opus", "flac", "aac", "pdf", "txt", "log", "md", "csv", "json", "xml", "ini", "cfg", "svg", "avif",
    ];
    p.extension().is_some_and(|e| EXTS.contains(&e.to_string_lossy().to_lowercase().as_str()))
}

/// A file:/// address for a path.
pub fn file_url(p: &Path) -> String {
    let mut out = String::from("file:///");
    for b in p.to_string_lossy().replace('\\', "/").bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~:".contains(&b) {
            out.push(b as char);
        } else {
            out += &format!("%{b:02X}");
        }
    }
    out
}

#[cfg(test)]
mod url_tests {
    #[test]
    fn file_urls() {
        assert_eq!(super::file_url(std::path::Path::new(r"C:\My Videos\a#1.mp4")), "file:///C:/My%20Videos/a%231.mp4");
    }
}
