//! The Apps view: the apps that are open now along the top (A switches to
//! one, Y / Menu closes it), and every installed app below, as the Start
//! menu lists them (A opens it, full screen). LB / RB jump between letters.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Id, Painter, Pos2, Rect, TextureHandle, Vec2};

use crate::files::fit;
use crate::input::Nav;
use crate::shell::{self, AppEntry, Window};

pub enum Out {
    None,
    Close,
    Launch(AppEntry),
    Switch(usize),
    Options,
    Menu,
}

pub struct Apps {
    pub list: Vec<AppEntry>,
    pub open: Vec<Window>,
    list_rx: Option<Receiver<Vec<AppEntry>>>,
    listed_at: Option<Instant>,
    open_at: Instant,
    pub sel: usize,
    pub in_open: bool,
    pub open_sel: usize,
    cols: usize,
    first_row: usize,
    icons: HashMap<String, Option<TextureHandle>>,
    icon_tx: Sender<String>,
    icon_rx: Receiver<(String, Option<egui::ColorImage>)>,
}

impl Apps {
    pub fn new(ctx: &egui::Context) -> Apps {
        let (icon_tx, icon_rx) = shell::icon_worker(ctx.clone());
        Apps {
            list: Vec::new(),
            open: Vec::new(),
            list_rx: None,
            listed_at: None,
            open_at: Instant::now() - Duration::from_secs(10),
            sel: 0,
            in_open: false,
            open_sel: 0,
            cols: 6,
            first_row: 0,
            icons: HashMap::new(),
            icon_tx,
            icon_rx,
        }
    }

    /// Called when the view opens: re-list the apps if the list is old.
    pub fn opened(&mut self, ctx: &egui::Context) {
        self.in_open = false;
        self.sel = 0;
        self.first_row = 0;
        self.open_at = Instant::now() - Duration::from_secs(10);
        if self.list_rx.is_none() && self.listed_at.is_none_or(|t| t.elapsed() > Duration::from_secs(300)) {
            let (tx, rx) = std::sync::mpsc::channel();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(shell::list_apps());
                ctx.request_repaint();
            });
            self.list_rx = Some(rx);
        }
    }

    pub fn loading(&self) -> bool {
        self.list_rx.is_some() && self.list.is_empty()
    }

    pub fn selected_window(&self) -> Option<&Window> {
        if self.in_open {
            self.open.get(self.open_sel)
        } else {
            None
        }
    }

    fn icon(&mut self, ctx: &egui::Context, key: &str) -> Option<TextureHandle> {
        match self.icons.get(key) {
            Some(t) => t.clone(),
            None => {
                self.icons.insert(key.to_string(), None);
                let _ = self.icon_tx.send(key.to_string());
                let _ = ctx;
                None
            }
        }
    }

    /// Per frame while the view is showing: new lists, icons, open windows.
    pub fn pump(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.list_rx {
            if let Ok(list) = rx.try_recv() {
                self.list = list;
                self.listed_at = Some(Instant::now());
                self.list_rx = None;
                self.sel = self.sel.min(self.list.len().saturating_sub(1));
            }
        }
        while let Ok((key, img)) = self.icon_rx.try_recv() {
            let tex = img.map(|i| ctx.load_texture(format!("icon:{key}"), i, egui::TextureOptions::LINEAR));
            self.icons.insert(key, tex);
        }
        if self.open_at.elapsed() >= Duration::from_secs(2) {
            self.open_at = Instant::now();
            let keep = self.open.get(self.open_sel).map(|w| w.hwnd);
            self.open = shell::windows();
            if let Some(i) = keep.and_then(|h| self.open.iter().position(|w| w.hwnd == h)) {
                self.open_sel = i;
            }
            self.open_sel = self.open_sel.min(self.open.len().saturating_sub(1));
            if self.open.is_empty() {
                self.in_open = false;
            }
            ctx.request_repaint_after(Duration::from_secs(2));
        }
    }

    fn letter(a: &AppEntry) -> char {
        a.name.chars().next().map(|c| if c.is_alphabetic() { c.to_ascii_uppercase() } else { '#' }).unwrap_or('#')
    }

    pub fn nav(&mut self, n: Nav) -> Out {
        if self.in_open {
            match n {
                Nav::Left => self.open_sel = self.open_sel.saturating_sub(1),
                Nav::Right => self.open_sel = (self.open_sel + 1).min(self.open.len().saturating_sub(1)),
                Nav::Down => {
                    self.in_open = false;
                    self.sel = self.open_sel.min(self.cols - 1).min(self.list.len().saturating_sub(1));
                }
                Nav::Accept => return self.open.get(self.open_sel).map_or(Out::None, |w| Out::Switch(w.hwnd)),
                Nav::Menu => return Out::Options,
                Nav::Back | Nav::Home => return Out::Close,
                _ => {}
            }
            return Out::None;
        }
        let len = self.list.len();
        let cols = self.cols.max(1);
        match n {
            Nav::X | Nav::Y => {}
            Nav::Left => self.sel = self.sel.saturating_sub(1),
            Nav::Right => self.sel = (self.sel + 1).min(len.saturating_sub(1)),
            Nav::Up if self.sel >= cols => self.sel -= cols,
            Nav::Up => {
                if !self.open.is_empty() {
                    self.in_open = true;
                    self.open_sel = self.open_sel.min(self.open.len() - 1);
                }
            }
            Nav::Down => {
                if self.sel + cols < len {
                    self.sel += cols;
                } else if self.sel / cols < len.saturating_sub(1) / cols {
                    self.sel = len - 1;
                }
            }
            // Jump to the next / previous first letter.
            Nav::NextTab => {
                if let Some(cur) = self.list.get(self.sel).map(Self::letter) {
                    if let Some(i) = self.list.iter().skip(self.sel).position(|a| Self::letter(a) != cur) {
                        self.sel += i;
                    }
                }
            }
            Nav::PrevSection | Nav::NextSection => {}
            Nav::PrevTab => {
                if let Some(cur) = self.list.get(self.sel).map(Self::letter) {
                    // Start of this letter, or if already there, start of the one before.
                    let start = |i: usize, list: &[AppEntry]| {
                        let l = Self::letter(&list[i]);
                        let mut j = i;
                        while j > 0 && Self::letter(&list[j - 1]) == l {
                            j -= 1;
                        }
                        j
                    };
                    let s = start(self.sel, &self.list);
                    self.sel = if s < self.sel || s == 0 { s } else { start(s - 1, &self.list) };
                    let _ = cur;
                }
            }
            Nav::Accept => return self.list.get(self.sel).cloned().map_or(Out::None, Out::Launch),
            Nav::Menu => return Out::Menu,
            Nav::Back | Nav::Home => return Out::Close,
            Nav::Quick => {}
        }
        Out::None
    }

    pub fn draw(&mut self, ui: &egui::Ui, p: &Painter, screen: Rect, s: f32, active: bool) -> Out {
        let ctx = ui.ctx().clone();
        let mut out = Out::None;
        let gray = |g: u8| Color32::from_gray(g);
        let left = screen.left() + crate::theme::MARGIN * s;
        let right = screen.right() - crate::theme::MARGIN * s;
        let mut y = screen.top() + 130.0 * s;
        let radius = CornerRadius::same((10.0 * s) as u8);

        // Open now.
        if !self.open.is_empty() {
            crate::theme::caption(p, Pos2::new(left, y + 10.0 * s), "Open now", s);
            y += 36.0 * s;
            let (tw, th, gap) = (340.0 * s, 84.0 * s, 16.0 * s);
            let fits = (((right - left) + gap) / (tw + gap)).floor().max(1.0) as usize;
            let first = (self.open_sel + 1).saturating_sub(fits);
            let windows: Vec<Window> = self.open.iter().skip(first).take(fits).cloned().collect();
            for (k, w) in windows.iter().enumerate() {
                let i = first + k;
                let r = Rect::from_min_size(Pos2::new(left + k as f32 * (tw + gap), y), Vec2::new(tw, th));
                let focused = active && self.in_open && i == self.open_sel;
                if focused {
                    crate::theme::selection(&p, r, 12.0 * s, s);
                } else {
                    p.rect_filled(r, radius, Color32::from_white_alpha(12));
                }
                let ic = Rect::from_center_size(Pos2::new(r.left() + 46.0 * s, r.center().y), Vec2::splat(48.0 * s));
                if let Some(t) = self.icon(&ctx, &w.exe) {
                    p.image(t.id(), ic, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                }
                let font = FontId::proportional(22.0 * s);
                p.text(Pos2::new(r.left() + 84.0 * s, r.center().y), Align2::LEFT_CENTER, fit(p, &w.title, &font, tw - 100.0 * s), font, if focused { Color32::WHITE } else { gray(210) });
                if active && crate::mouse_clicked(ui, r, Id::unique(("open-app", w.hwnd))) {
                    if focused {
                        out = Out::Switch(w.hwnd);
                    } else {
                        self.in_open = true;
                        self.open_sel = i;
                    }
                }
            }
            y += th + 40.0 * s;
        }

        // All apps.
        crate::theme::caption(p, Pos2::new(left, y + 10.0 * s), "All apps", s);
        if let Some(a) = self.list.get(self.sel).filter(|_| !self.in_open) {
            p.text(Pos2::new(right, y + 10.0 * s), Align2::RIGHT_CENTER, format!("{}  \u{00B7}  LB / RB jump by letter", Self::letter(a)), FontId::proportional(20.0 * s), gray(130));
        }
        y += 40.0 * s;
        if self.loading() {
            p.text(Pos2::new(screen.center().x, y + 120.0 * s), Align2::CENTER_CENTER, "Finding your apps\u{2026}", FontId::proportional(28.0 * s), gray(170));
            ctx.request_repaint_after(Duration::from_millis(200));
            return out;
        }
        let (tw, th, gap) = (200.0 * s, 176.0 * s, 18.0 * s);
        self.cols = (((right - left) + gap) / (tw + gap)).floor().max(1.0) as usize;
        let rows_fit = (((screen.bottom() - 120.0 * s) - y + gap) / (th + gap)).floor().max(1.0) as usize;
        let row = self.sel / self.cols;
        if row < self.first_row {
            self.first_row = row;
        } else if row >= self.first_row + rows_fit {
            self.first_row = row + 1 - rows_fit;
        }
        // Centre the grid.
        let used = self.cols as f32 * (tw + gap) - gap;
        let gx = left + ((right - left) - used) / 2.0;
        let first = self.first_row * self.cols;
        let shown: Vec<AppEntry> = self.list.iter().skip(first).take(rows_fit * self.cols).cloned().collect();
        let mut clicked = None;
        for (k, a) in shown.iter().enumerate() {
            let i = first + k;
            let (cx, cy) = ((k % self.cols) as f32, (k / self.cols) as f32);
            let r = Rect::from_min_size(Pos2::new(gx + cx * (tw + gap), y + cy * (th + gap)), Vec2::new(tw, th));
            let focused = active && !self.in_open && i == self.sel;
            if focused {
                crate::theme::selection(&p, r, 12.0 * s, s);
            } else {
                p.rect_filled(r, radius, Color32::from_white_alpha(10));
            }
            let ic = Rect::from_center_size(Pos2::new(r.center().x, r.top() + 66.0 * s), Vec2::splat(72.0 * s));
            match self.icon(&ctx, &a.target()) {
                Some(t) => {
                    p.image(t.id(), ic, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                }
                None => {
                    p.rect_filled(ic.shrink(6.0 * s), CornerRadius::same((12.0 * s) as u8), Color32::from_white_alpha(20));
                    p.text(ic.center(), Align2::CENTER_CENTER, Self::letter(a).to_string(), FontId::proportional(34.0 * s), gray(200));
                }
            }
            let font = FontId::proportional(20.0 * s);
            p.text(Pos2::new(r.center().x, r.bottom() - 36.0 * s), Align2::CENTER_CENTER, fit(p, &a.name, &font, tw - 20.0 * s), font, if focused { Color32::WHITE } else { gray(215) });
            if active && crate::mouse_clicked(ui, r, Id::unique(("app", i))) {
                clicked = Some(i);
            }
        }
        if let Some(i) = clicked {
            if i == self.sel && !self.in_open {
                out = self.list.get(i).cloned().map_or(Out::None, Out::Launch);
            } else {
                self.sel = i;
                self.in_open = false;
            }
        }
        out
    }
}
