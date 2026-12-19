//! The sections beside Games, switched with LB / RB: Store (game stores in
//! their own launchers), Media (Stremio first,
//! streaming services, media apps, your Videos / Music / Pictures) and Apps
//! (installed apps in categories, sorted automatically; X pins one to
//! Favourites, and its Options move it to another category).

use std::collections::{HashMap, HashSet};
use crate::theme::Motion;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, CornerRadius, FontFamily, FontId, Id, Painter, Pos2, Rect, Stroke, StrokeKind, TextureHandle, Vec2};

use crate::files::fit;
use crate::input::Nav;
use crate::shell::{self, AppEntry};
use crate::theme;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section {
    Games,
    Apps,
    Media,
    Store,
}

pub const SECTIONS: [(Section, &str); 4] = [(Section::Games, "Games"), (Section::Apps, "Apps"), (Section::Media, "Media"), (Section::Store, "Store")];

/// Categories, in tab order. "Media" apps show in the Media section instead.
pub const CATEGORIES: [&str; 8] = ["Media", "Browsers", "Communication", "Gaming", "Productivity", "Creative", "Tools", "Other"];

/// A category from an app's name (words that commonly appear in it).
pub fn auto_category(name: &str) -> &'static str {
    let n = name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| n.contains(w));
    if has(&[
        "stremio", "vlc", "plex", "kodi", "spotify", "jellyfin", "emby", "mpc-hc", "mpc-be", "potplayer", "media player", "netflix", "disney",
        "prime video", "youtube", "apple tv", "apple music", "itunes", "tidal", "deezer", "foobar2000", "musicbee", "winamp", "mpv", "twitch",
        "crunchyroll", "hulu", "photos", "movies & tv", "films & tv", "audible", "pocket casts", "infuse",
    ]) {
        "Media"
    } else if has(&["edge", "chrome", "firefox", "brave", "opera", "vivaldi", "tor browser", "browser"]) && !has(&["chromecast"]) {
        "Browsers"
    } else if has(&["discord", "teams", "slack", "zoom", "whatsapp", "telegram", "signal", "skype", "outlook", "thunderbird", "mail", "messenger", "phone link"]) {
        "Communication"
    } else if has(&[
        "steam", "gog galaxy", "epic games", "ubisoft", "ea app", "battle.net", "xbox", "playnite", "geforce", "nvidia", "amd software",
        "adrenalin", "afterburner", "rivatuner", "ds4windows", "parsec", "moonlight", "sunshine", "game bar", "rockstar", "launcher", "itch.io",
    ]) || n == "ea" {
        "Gaming"
    } else if has(&[
        "microsoft word", "excel", "powerpoint", "onenote", "notion", "obsidian", "office", "acrobat", "libreoffice", "notepad", "calculator", "calendar",
        "to do", "onedrive", "dropbox", "google drive", "evernote", "clock", "sticky notes",
    ]) {
        "Productivity"
    } else if has(&[
        "photoshop", "gimp", "blender", "obs", "davinci", "premiere", "after effects", "paint", "krita", "inkscape", "audacity", "handbrake",
        "clipchamp", "figma", "canva", "lightroom", "snipping", "camera",
    ]) {
        "Creative"
    } else if has(&[
        "settings", "control panel", "terminal", "powershell", "command prompt", "task manager", "file explorer", "7-zip", "winrar",
        "everything", "powertoys", "visual studio", "vs code", "git bash", "github", "putty", "ccleaner", "cpu-z", "hwinfo", "crystal", "remote desktop",
        "virtualbox", "vmware", "security", "registry", "disk", "device manager", "event viewer", "services", "recovery", "defragment",
        "system", "windows tools", "administrative", "logitech", "g hub", "msi center", "razer", "icue", "armoury", "dolby", "dts sound", "firmware", "driver", "verifier", "debug", "management", "app recovery", "sdk", "odbc", "iscsi", "diagnostic", "cleanup", "magnifier", "narrator", "on-screen keyboard", "character map", "steps recorder",
    ]) {
        "Tools"
    } else {
        "Other"
    }
}

/// Streaming services, opened in the built-in browser (unless their app is installed).
const SERVICES: [(&str, &str, (u8, u8, u8)); 6] = [
    ("Netflix", "https://www.netflix.com/", (184, 18, 26)),
    ("YouTube", "https://www.youtube.com/", (176, 22, 22)),
    ("Disney+", "https://www.disneyplus.com/", (16, 52, 150)),
    ("Prime Video", "https://www.primevideo.com/", (0, 118, 170)),
    ("Twitch", "https://www.twitch.tv/", (100, 65, 165)),
    ("Spotify", "https://open.spotify.com/", (24, 140, 70)),
];
/// Game stores: each launcher's own store, when the launcher is installed (its
/// Start-menu name), through the store link it registers; launchers without a
/// known store link open their app, where the store is a tab.
const STORES: [(&str, &str, &str); 10] = [
    ("Steam", "steam", "steam://store"),
    ("Epic Games Store", "epic games launcher", "com.epicgames.launcher://store"),
    ("GOG Galaxy", "gog galaxy", ""),
    ("Xbox", "xbox", ""),
    ("Microsoft Store", "microsoft store", "ms-windows-store://home"),
    ("Ubisoft Connect", "ubisoft connect", ""),
    ("EA app", "ea", ""),
    ("Battle.net", "battle.net", ""),
    ("Amazon Games", "amazon games", ""),
    ("itch", "itch", ""),
];
/// The GOG tile when GOG Galaxy isn't installed: Hearth's own GOG store.
pub const GOG_STORE: &str = "hearth:store/gog";
const STREMIO_WEB: &str = "https://web.stremio.com/";
const STREMIO_COLOUR: (u8, u8, u8) = (88, 60, 180);

#[derive(Clone)]
pub enum Tile {
    App(AppEntry),
    Web { name: String, url: String, colour: Color32 },
    Folder { name: String, path: PathBuf },
    /// A launcher's store: opened through `uri`, else the launcher itself.
    Store { name: String, app: AppEntry, uri: String },
}

impl Tile {
    pub fn name(&self) -> &str {
        match self {
            Tile::App(a) => &a.name,
            Tile::Web { name, .. } | Tile::Folder { name, .. } | Tile::Store { name, .. } => name,
        }
    }
}

/// What the home screen should do.
pub enum Out {
    None,
    /// Up from the first row: the status icons by the clock.
    Top,
    Open(Tile),
}

/// The Apps section's tabs: Favourites (if any pinned), All, then each
/// category that has apps (Media apps are in the Media section).
#[derive(Clone, PartialEq, Debug)]
pub enum Tab {
    Favourites,
    All,
    Category(&'static str),
}

impl Tab {
    pub fn name(&self) -> &str {
        match self {
            Tab::Favourites => "Favourites",
            Tab::All => "All",
            Tab::Category(c) => c,
        }
    }
}

pub struct Sections {
    pub section: Section,
    apps: Vec<AppEntry>,
    /// Every app listed, games included (to find the launchers' stores).
    all_apps: Vec<AppEntry>,
    list_rx: Option<Receiver<Vec<AppEntry>>>,
    listed_at: Option<Instant>,
    /// Category overrides (app id → category) and pinned app ids.
    overrides: HashMap<String, String>,
    pins: HashSet<String>,
    /// Library games (simplified names): their Start-menu entries stay in Games.
    games: HashSet<String>,
    folders: Vec<(&'static str, PathBuf)>,
    pub media: Vec<Tile>,
    pub store: Vec<Tile>,
    pub store_sel: usize,
    pub tabs: Vec<Tab>,
    pub tab: usize,
    /// The tiles on the Apps tab shown.
    pub shown: Vec<AppEntry>,
    pub media_sel: usize,
    pub apps_sel: usize,
    cols: usize,
    /// App windows open now (refreshed every second or so), for the Open badge.
    open: Vec<shell::Window>,
    open_at: Option<Instant>,
    icons: HashMap<String, Option<TextureHandle>>,
    icon_tx: Sender<String>,
    icon_rx: Receiver<(String, Option<egui::ColorImage>)>,
}

impl Sections {
    pub fn new(ctx: &egui::Context) -> Sections {
        let (icon_tx, icon_rx) = shell::icon_worker(ctx.clone());
        let mut s = Sections {
            section: Section::Games,
            apps: Vec::new(),
            all_apps: Vec::new(),
            list_rx: None,
            listed_at: None,
            overrides: crate::prefs::app_categories(),
            pins: crate::prefs::app_pins(),
            games: HashSet::new(),
            folders: Vec::new(),
            media: Vec::new(),
            store: Vec::new(),
            store_sel: 0,
            tabs: vec![Tab::All],
            tab: 0,
            shown: Vec::new(),
            media_sel: 0,
            apps_sel: 0,
            cols: 4,
            open: Vec::new(),
            open_at: None,
            icons: HashMap::new(),
            icon_tx,
            icon_rx,
        };
        s.rebuild();
        s
    }

    /// The library's games, so the Apps section leaves them out.
    pub fn set_games<'a>(&mut self, names: impl Iterator<Item = &'a str>) {
        self.games = names.map(simple).filter(|n| !n.is_empty()).collect();
        self.rebuild();
    }

    /// Switch section by `dir` (LB -1, RB +1), wrapping round.
    pub fn switch(&mut self, ctx: &egui::Context, dir: i32) {
        let i = SECTIONS.iter().position(|(s, _)| *s == self.section).unwrap_or(0) as i32;
        self.section = SECTIONS[(i + dir).rem_euclid(SECTIONS.len() as i32) as usize].0;
        if self.section != Section::Games {
            self.refresh(ctx);
        }
    }

    /// List the apps again if the list is older than five minutes.
    pub fn refresh(&mut self, ctx: &egui::Context) {
        if self.folders.is_empty() {
            self.folders = shell::known_folders().into_iter().filter(|(n, _)| matches!(*n, "Videos" | "Music" | "Pictures")).collect();
            self.rebuild();
        }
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
        self.list_rx.is_some() && self.apps.is_empty()
    }

    pub fn category(&self, a: &AppEntry) -> &str {
        match self.overrides.get(&a.id) {
            Some(c) if CATEGORIES.contains(&c.as_str()) => c,
            _ => auto_category(&a.name),
        }
    }

    pub fn pinned(&self, a: &AppEntry) -> bool {
        self.pins.contains(&a.id)
    }

    /// Media tiles, Apps tabs and the shown apps, from the app list and choices.
    fn rebuild(&mut self) {
        if !self.games.is_empty() {
            let games = std::mem::take(&mut self.games);
            // The same name, or one starting the other ("Crimson Desert" / "Crimson Desert Enhanced").
            self.apps.retain(|a| {
                let n = simple(&a.name);
                !(games.contains(&n) || n.len() >= 6 && games.iter().any(|g| g.starts_with(&n) || n.starts_with(g.as_str()) && g.len() >= 6))
            });
            self.games = games;
        }
        let media_apps: Vec<AppEntry> = self.apps.iter().filter(|a| self.category(a) == "Media").cloned().collect();
        let is_stremio = |a: &AppEntry| a.name.to_lowercase().contains("stremio");
        let mut media = Vec::new();
        // Stremio first: its app, or Stremio Web.
        match media_apps.iter().find(|a| is_stremio(a)) {
            Some(a) => media.push(Tile::App(a.clone())),
            None => media.push(Tile::Web { name: "Stremio".into(), url: STREMIO_WEB.into(), colour: rgb(STREMIO_COLOUR) }),
        }
        // Services, unless their own app is installed.
        for (name, url, c) in SERVICES {
            let low = name.to_lowercase();
            if !media_apps.iter().any(|a| a.name.to_lowercase().starts_with(&low)) {
                media.push(Tile::Web { name: name.into(), url: url.into(), colour: rgb(c) });
            }
        }
        media.extend(media_apps.iter().filter(|a| !is_stremio(a)).cloned().map(Tile::App));
        media.extend(self.folders.iter().map(|(n, p)| Tile::Folder { name: (*n).to_string(), path: p.clone() }));
        self.media = media;
        self.media_sel = self.media_sel.min(self.media.len().saturating_sub(1));
        self.store = STORES
            .iter()
            .filter_map(|(name, start, uri)| {
                let app = self.all_apps.iter().find(|a| a.name.to_lowercase() == *start)?;
                Some(Tile::Store { name: (*name).into(), app: app.clone(), uri: (*uri).into() })
            })
            .collect();
        if !self.store.iter().any(|t| t.name() == "GOG Galaxy") {
            let at = self.store.iter().position(|t| t.name() == "Steam").map_or(0, |i| i + 1);
            self.store.insert(at, Tile::Web { name: "GOG".into(), url: GOG_STORE.into(), colour: Color32::from_rgb(110, 40, 140) });
        }
        self.store_sel = self.store_sel.min(self.store.len().saturating_sub(1));

        let keep = self.tabs.get(self.tab).cloned();
        let mut tabs = Vec::new();
        if self.apps.iter().any(|a| self.pinned(a)) {
            tabs.push(Tab::Favourites);
        }
        tabs.push(Tab::All);
        for c in CATEGORIES.iter().skip(1) {
            if self.apps.iter().any(|a| self.category(a) == *c) {
                tabs.push(Tab::Category(c));
            }
        }
        self.tab = keep.and_then(|k| tabs.iter().position(|t| *t == k)).unwrap_or_else(|| tabs.iter().position(|t| *t == Tab::All).unwrap_or(0));
        self.tabs = tabs;
        self.fill_tab();
    }

    fn fill_tab(&mut self) {
        let tab = self.tabs.get(self.tab).cloned().unwrap_or(Tab::All);
        self.shown = self
            .apps
            .iter()
            .filter(|a| match &tab {
                Tab::Favourites => self.pinned(a),
                Tab::All => self.category(a) != "Media",
                Tab::Category(c) => self.category(a) == *c,
            })
            .cloned()
            .collect();
        self.apps_sel = self.apps_sel.min(self.shown.len().saturating_sub(1));
    }

    /// The tile selected in the section showing.
    pub fn selected_tile(&self) -> Option<Tile> {
        match self.section {
            Section::Media => self.media.get(self.media_sel).cloned(),
            Section::Store => self.store.get(self.store_sel).cloned(),
            Section::Apps => self.shown.get(self.apps_sel).cloned().map(Tile::App),
            Section::Games => None,
        }
    }

    /// The app selected in the Apps section (for its Options).
    pub fn selected_app(&self) -> Option<&AppEntry> {
        match self.section {
            Section::Apps => self.shown.get(self.apps_sel),
            Section::Media | Section::Store => match self.wide_tiles().get(self.wide_sel()) {
                Some(Tile::App(a)) => Some(a),
                _ => None,
            },
            Section::Games => None,
        }
    }

    /// Media and Store: wide tiles, and the selected one.
    fn wide_tiles(&self) -> &Vec<Tile> {
        if self.section == Section::Store { &self.store } else { &self.media }
    }

    fn wide_sel(&self) -> usize {
        if self.section == Section::Store { self.store_sel } else { self.media_sel }
    }

    pub fn toggle_pin(&mut self, id: &str) {
        if !self.pins.remove(id) {
            self.pins.insert(id.to_string());
        }
        crate::prefs::set_app_pins(&self.pins);
        self.rebuild();
    }

    /// Move an app to a category (its automatic one clears the override).
    pub fn set_category(&mut self, a: &AppEntry, cat: &str) {
        if auto_category(&a.name) == cat {
            self.overrides.remove(&a.id);
        } else {
            self.overrides.insert(a.id.clone(), cat.to_string());
        }
        crate::prefs::set_app_categories(&self.overrides);
        self.rebuild();
    }

    pub fn icon(&mut self, key: &str) -> Option<TextureHandle> {
        match self.icons.get(key) {
            Some(t) => t.clone(),
            None => {
                self.icons.insert(key.to_string(), None);
                let _ = self.icon_tx.send(key.to_string());
                None
            }
        }
    }

    /// Per frame while a section shows: new app lists and icons.
    /// The window of `a`, when it is open.
    pub fn window_of(&self, a: &AppEntry) -> Option<&shell::Window> {
        shell::app_window(a, &self.open)
    }

    /// Look at the open windows again on the next frame.
    pub fn recheck_open(&mut self) {
        self.open_at = None;
    }

    pub fn pump(&mut self, ctx: &egui::Context) {
        if self.open_at.is_none_or(|t| t.elapsed() > Duration::from_millis(1200)) {
            self.open = shell::windows();
            self.open_at = Some(Instant::now());
        }
        ctx.request_repaint_after(Duration::from_millis(1300));
        if let Some(rx) = &self.list_rx {
            if let Ok(list) = rx.try_recv() {
                self.all_apps = list.clone();
                self.apps = list;
                self.listed_at = Some(Instant::now());
                self.list_rx = None;
                self.rebuild();
            }
        }
        self.take_icons(ctx);
    }

    /// Icons the worker has made (also for Your games' tiles, outside the sections).
    pub fn take_icons(&mut self, ctx: &egui::Context) {
        while let Ok((key, img)) = self.icon_rx.try_recv() {
            let tex = img.map(|i| ctx.load_texture(format!("icon:{key}"), i, egui::TextureOptions::LINEAR));
            self.icons.insert(key, tex);
        }
    }

    pub fn nav(&mut self, n: Nav) -> Out {
        let (len, cols) = match self.section {
            Section::Media => (self.media.len(), self.cols),
            Section::Store => (self.store.len(), self.cols),
            Section::Apps => (self.shown.len(), self.cols),
            Section::Games => return Out::None,
        };
        let cols = cols.max(1);
        let sel = match self.section {
            Section::Media => &mut self.media_sel,
            Section::Store => &mut self.store_sel,
            _ => &mut self.apps_sel,
        };
        match n {
            Nav::Left => *sel = sel.saturating_sub(1),
            Nav::Right => {
                if *sel + 1 < len {
                    *sel += 1;
                }
            }
            Nav::Up if *sel >= cols => *sel -= cols,
            Nav::Up => return Out::Top,
            Nav::Down => {
                if *sel + cols < len {
                    *sel += cols;
                } else if *sel / cols < len.saturating_sub(1) / cols {
                    *sel = len - 1;
                }
            }
            Nav::Accept => {
                return self.selected_tile().map_or(Out::None, Out::Open);
            }
            Nav::X => {
                if let Some(id) = self.selected_app().map(|a| a.id.clone()) {
                    self.toggle_pin(&id);
                }
            }
            Nav::PrevSection | Nav::NextSection if self.section == Section::Apps && !self.tabs.is_empty() => {
                let d = if n == Nav::NextSection { 1 } else { -1 };
                self.tab = (self.tab as i32 + d).rem_euclid(self.tabs.len() as i32) as usize;
                self.apps_sel = 0;
                self.fill_tab();
            }
            _ => {}
        }
        Out::None
    }

    /// Tile grid for the section; returns a tile chosen with the mouse.
    pub fn draw(&mut self, ui: &egui::Ui, p: &Painter, screen: Rect, s: f32, active: bool) -> Out {
        let ctx = ui.ctx().clone();
        // Media and Store: wide tiles.
        let media = matches!(self.section, Section::Media | Section::Store);
        let top = screen.top() + 140.0 * s;
        let bottom = screen.bottom() - 120.0 * s;
        if self.section == Section::Store && self.store.is_empty() {
            let msg = if self.list_rx.is_some() { "Finding your stores\u{2026}" } else { "No game launchers with a store are installed" };
            p.text(screen.center(), Align2::CENTER_CENTER, msg, FontId::proportional(28.0 * s), theme::text_soft());
            return Out::None;
        }
        if !media && self.loading() {
            p.text(screen.center(), Align2::CENTER_CENTER, "Finding your apps\u{2026}", FontId::proportional(28.0 * s), theme::text_soft());
            ctx.request_repaint_after(Duration::from_millis(200));
            return Out::None;
        }
        let tiles: Vec<Tile> = if media { self.wide_tiles().clone() } else { self.shown.iter().cloned().map(Tile::App).collect() };
        if tiles.is_empty() {
            p.text(screen.center(), Align2::CENTER_CENTER, "Nothing here yet", FontId::new(36.0 * s, FontFamily::Name(crate::BOLD.into())), Color32::WHITE);
            p.text(screen.center() + Vec2::new(0.0, 50.0 * s), Align2::CENTER_CENTER, "Press X on an app to pin it to Favourites", FontId::proportional(24.0 * s), theme::text_soft());
            return Out::None;
        }
        // Media: wide tiles; Apps: icon tiles like the cover grid's width.
        let (tw, th, gap) = if media { (330.0 * s, 186.0 * s, 26.0 * s) } else { (200.0 * s, 176.0 * s, 24.0 * s) };
        let margin = theme::MARGIN * s;
        let cols = (((screen.width() - 2.0 * margin + gap) / (tw + gap)).floor() as usize).max(1);
        self.cols = cols;
        let sel = if media { self.wide_sel() } else { self.apps_sel };
        let grid_w = cols.min(tiles.len()).max(1) as f32 * (tw + gap) - gap;
        let grid_w = grid_w.max(cols as f32 * (tw + gap) - gap);
        let x0 = screen.center().x - grid_w / 2.0;
        let row_h = th + gap;
        let first_row = (sel / cols).saturating_sub(1);
        let scroll = ctx.animate_value_m(Id::unique(("section-scroll", self.section as u8)), first_row as f32 * row_h, 0.18);
        let gp = p.with_clip_rect(Rect::from_min_max(Pos2::new(screen.left(), top - 20.0 * s), Pos2::new(screen.right(), bottom)));
        let mut out = Out::None;
        let order: Vec<usize> = (0..tiles.len()).filter(|&i| i != sel).chain((sel < tiles.len()).then_some(sel)).collect();
        for i in order {
            let t = &tiles[i];
            let (row, col) = (i / cols, i % cols);
            let y = top + row as f32 * row_h - scroll;
            if y > bottom || y + th < top - 20.0 * s {
                continue;
            }
            let focused = active && i == sel;
            let grow = theme::ease_out(ctx.animate_bool_m(Id::unique(("tile-grow", self.section as u8, t.name().to_string())), focused, 0.16));
            let base = Rect::from_min_size(Pos2::new(x0 + col as f32 * (tw + gap), y), Vec2::new(tw, th));
            let r = base.expand2(Vec2::new(tw, th) * 0.035 * grow).translate(Vec2::new(0.0, -4.0 * s * grow));
            let round = 12.0 * s;
            theme::shadow(&gp, r, round, s, 0.6 + 0.7 * grow);
            if grow > 0.01 {
                theme::glow(&gp, r, round, s, grow);
            }
            let fill = match t {
                Tile::Web { colour, .. } => *colour,
                _ => theme::RAISED,
            };
            gp.rect_filled(r, theme::radius(round), fill);
            if let Tile::Web { .. } = t {
                // A soft sheen from the top.
                gp.rect_filled(Rect::from_min_max(r.min, Pos2::new(r.right(), r.center().y)), CornerRadius { nw: round as u8, ne: round as u8, sw: 0, se: 0 }, Color32::from_white_alpha(10));
            }
            self.draw_tile(&gp, t, r, s, media, focused);
            if focused {
                gp.rect_stroke(r, theme::radius(round), Stroke::new(3.0 * s, theme::accent()), StrokeKind::Inside);
            }
            if active && crate::mouse_clicked(ui, r, Id::unique(("tile", self.section as u8, i))) {
                if i == sel {
                    out = Out::Open(t.clone());
                } else if self.section == Section::Store {
                    self.store_sel = i;
                } else if media {
                    self.media_sel = i;
                } else {
                    self.apps_sel = i;
                }
            }
        }
        out
    }

    fn draw_tile(&mut self, p: &Painter, t: &Tile, r: Rect, s: f32, media: bool, focused: bool) {
        let ink = if focused { Color32::WHITE } else { theme::TEXT };
        let name_font = |size: f32| FontId::new(size * s, FontFamily::Name(crate::BOLD.into()));
        match t {
            Tile::Web { name, .. } => {
                p.text(r.center() - Vec2::new(0.0, 8.0 * s), Align2::CENTER_CENTER, name, name_font(34.0), Color32::WHITE);
                let sub = if name == "Stremio" { "Stremio Web" } else if self.section == Section::Store { "Store" } else { "Web" };
                p.text(Pos2::new(r.center().x, r.bottom() - 28.0 * s), Align2::CENTER_CENTER, sub, FontId::proportional(18.0 * s), Color32::from_white_alpha(170));
            }
            Tile::Folder { name, .. } => {
                let glyph = match name.as_str() {
                    "Videos" => "\u{E8B2}",
                    "Music" => "\u{E8D6}",
                    _ => "\u{EB9F}",
                };
                p.text(r.center() - Vec2::new(0.0, 22.0 * s), Align2::CENTER_CENTER, glyph, FontId::new(54.0 * s, FontFamily::Name(crate::ICONS.into())), theme::accent());
                p.text(Pos2::new(r.center().x, r.bottom() - 34.0 * s), Align2::CENTER_CENTER, name, name_font(24.0), ink);
            }
            Tile::App(a) | Tile::Store { app: a, .. } => {
                let key = a.target();
                let icon = self.icon(&key);
                let (ic, name_pos, size) = if media {
                    (Rect::from_center_size(r.center() - Vec2::new(0.0, 22.0 * s), Vec2::splat(80.0 * s)), Pos2::new(r.center().x, r.bottom() - 30.0 * s), 24.0)
                } else {
                    (Rect::from_center_size(Pos2::new(r.center().x, r.top() + 66.0 * s), Vec2::splat(72.0 * s)), Pos2::new(r.center().x, r.bottom() - 36.0 * s), 20.0)
                };
                match icon {
                    Some(tex) => {
                        p.image(tex.id(), ic, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                    }
                    None => {
                        let letter = a.name.chars().next().unwrap_or('?').to_uppercase().to_string();
                        p.rect_filled(ic.shrink(6.0 * s), theme::radius(12.0 * s), Color32::from_white_alpha(20));
                        p.text(ic.center(), Align2::CENTER_CENTER, letter, FontId::proportional(34.0 * s), theme::text_soft());
                    }
                }
                let font = if media { name_font(size) } else { FontId::proportional(size * s) };
                p.text(name_pos, Align2::CENTER_CENTER, fit(p, t.name(), &font, r.width() - 24.0 * s), font, ink);
                if self.pinned(a) {
                    crate::star(p, r.left_top() + Vec2::splat(20.0 * s), 11.0 * s, theme::WARN);
                }
                if self.window_of(a).is_some() {
                    // Open now: a small "Open" pill, top right.
                    let font = FontId::new(14.0 * s, FontFamily::Name(crate::BOLD.into()));
                    let g = p.layout_no_wrap("Open".into(), font, Color32::WHITE);
                    let pill = Rect::from_min_size(Pos2::new(r.right() - 12.0 * s - g.size().x - 26.0 * s, r.top() + 10.0 * s), Vec2::new(g.size().x + 26.0 * s, 22.0 * s));
                    p.rect_filled(pill, CornerRadius::same((11.0 * s) as u8), Color32::from_rgb(46, 140, 70));
                    p.circle_filled(Pos2::new(pill.left() + 10.0 * s, pill.center().y), 3.5 * s, Color32::WHITE);
                    p.galley(Pos2::new(pill.left() + 17.0 * s, pill.center().y - g.size().y / 2.0), g, Color32::WHITE);
                }
            }
        }
    }
}

/// A name for matching: letters and digits only, lower case ("Battlefield™ 6" → "battlefield6").
fn simple(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn rgb(c: (u8, u8, u8)) -> Color32 {
    Color32::from_rgb(c.0, c.1, c.2)
}

#[cfg(test)]
mod tests {
    use super::auto_category;

    #[test]
    fn sorts_apps() {
        assert_eq!(auto_category("Stremio"), "Media");
        assert_eq!(auto_category("VLC media player"), "Media");
        assert_eq!(auto_category("Google Chrome"), "Browsers");
        assert_eq!(auto_category("Discord"), "Communication");
        assert_eq!(auto_category("Steam"), "Gaming");
        assert_eq!(auto_category("EA"), "Gaming");
        assert_eq!(auto_category("Logitech G HUB"), "Tools");
        assert_eq!(auto_category("OBS Studio"), "Creative");
        assert_eq!(auto_category("Windows PowerShell"), "Tools");
        assert_eq!(auto_category("Some Unknown Thing"), "Other");
    }
}
