//! The game stores in Hearth's own look: shelves of games (specials, top
//! sellers, new releases, coming soon, and search results), a page for each
//! game, and its screenshots. Three shops, all from their public store data
//! and none needing an account:
//!
//! - Steam: buying hands over to the Steam client's own page for the game.
//! - GOG: buying opens the game's page on gog.com in the built-in browser.
//! - Microsoft Store: Game Pass lists and the Microsoft catalog; buying hands
//!   over to the Microsoft Store app.
//!
//! Games already owned open in the library instead. Every game is looked up
//! before it shows: that fills its price and page, keeps out what isn't a game
//! (hardware, demos, soundtracks) and leaves out adult-only titles.

use std::collections::{HashMap, HashSet, VecDeque};
use crate::theme::Motion;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, ColorImage, CornerRadius, FontId, Id, Painter, Pos2, Rect, Stroke, StrokeKind, TextureHandle, Vec2};
use serde_json::Value;

use crate::files::fit;
use crate::input::Nav;
use crate::theme;

#[path = "store_browse.rs"]
mod browse;

/// Which store the view shows.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Shop {
    Steam,
    Gog,
    Microsoft,
}

impl Shop {
    pub fn name(self) -> &'static str {
        match self {
            Shop::Steam => "Steam",
            Shop::Gog => "GOG",
            Shop::Microsoft => "Microsoft Store",
        }
    }

    /// "the Steam Store", "GOG", "the Microsoft Store".
    fn title(self) -> &'static str {
        match self {
            Shop::Steam => "the Steam Store",
            Shop::Gog => "GOG",
            Shop::Microsoft => "the Microsoft Store",
        }
    }
}

pub enum Out {
    None,
    Close,
    Menu,
    Search,
    /// Buy (or get, or wishlist) the game in its shop's own place: a `steam:`
    /// or `ms-windows-store:` link, or a web page.
    Buy { name: String, link: String },
    /// An owned game: its card in the library, by its key (see `Detail::own_key`).
    Library(String),
}

#[derive(Clone, Default)]
struct Item {
    id: String,
    name: String,
    /// Wide capsule art (lists give it; otherwise the details' header).
    capsule: String,
    /// Browse knows these before the details: price, and release date · reviews.
    price: Option<Price>,
    facts: String,
    /// Art to use when `capsule` is missing (Steam: the search row's small capsule).
    alt: String,
    /// From a feed that already keeps to games and leaves out adult titles: shown without a lookup.
    listed: bool,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub enum Price {
    #[default]
    None,
    Free,
    /// Final and (when discounted) original price, as the shop formats them, and the discount.
    Paid { now: String, was: Option<String>, off: u8 },
    /// Not out yet: its release date.
    Soon(String),
}

#[derive(Clone, Default, Debug)]
pub struct Detail {
    pub name: String,
    pub kind: String,
    pub about: String,
    pub genres: Vec<String>,
    pub devs: String,
    pub released: String,
    pub price: Price,
    /// Wide art (tiles).
    pub header: String,
    /// Wide art without a title, for the backdrop; `background` if it is missing.
    pub hero: String,
    pub background: String,
    /// Transparent title logo (empty: the name is drawn).
    pub logo: String,
    /// (thumbnail, full size)
    pub shots: Vec<(String, String)>,
    pub metacritic: Option<u32>,
    /// Average rating out of 5.
    pub stars: Option<f32>,
    pub reviews: Option<u64>,
    pub controller: Option<String>,
    pub adult: bool,
    /// The full description, a line per paragraph.
    pub long: String,
    /// System requirements, a line each (e.g. "OS: 64-bit Windows 11").
    pub minimum: String,
    pub recommended: String,
    pub languages: String,
    /// Where buying happens (see `Out::Buy`).
    pub link: String,
    /// What the library knows the game by: a Steam app id, a GOG id, a Store package family name.
    pub own_key: String,
}

impl Detail {
    /// Shown in the store: games only, not adult-only ones.
    fn shown(&self) -> bool {
        self.kind == "game" && !self.adult
    }
}

struct Shelf {
    title: String,
    items: Vec<Item>,
    sel: usize,
    /// Moved along by the player: until then the first game stays selected as games arrive.
    moved: bool,
    /// Its "See all" tile at the end: Browse set to this.
    more: Option<browse::Filter>,
}

enum Job {
    Lists,
    Search(String),
    Detail(String),
    Image(String, (u32, u32)),
    /// A page of Browse: what, from where, and which Browse asked.
    Browse(browse::Filter, usize, u64),
}

/// Shelves (title, games), with the details that came with them (GOG sends them in the lists).
type Lists = (Vec<(String, Vec<Item>)>, Vec<(String, Detail)>);

enum Msg {
    Lists(Result<Lists, String>),
    Search(String, Result<(Vec<Item>, Vec<(String, Detail)>), String>),
    Detail(String, Option<Detail>),
    /// GOG: the description (short and full), which its catalog leaves out.
    About(String, String, String),
    Browse(u64, Result<browse::Results, String>),
    Image(String, Option<ColorImage>),
}

/// A queue the workers share; `front` jobs (what's on screen) go first.
#[derive(Default)]
struct Queue {
    jobs: Mutex<(VecDeque<Job>, bool)>,
    cv: Condvar,
}

impl Queue {
    fn push(&self, j: Job, front: bool) {
        let mut q = self.jobs.lock().unwrap();
        if front {
            q.0.push_front(j);
        } else {
            q.0.push_back(j);
        }
        self.cv.notify_one();
    }

    fn pop(&self) -> Option<Job> {
        let mut q = self.jobs.lock().unwrap();
        loop {
            if q.1 {
                return None;
            }
            if let Some(j) = q.0.pop_front() {
                return Some(j);
            }
            q = self.cv.wait(q).unwrap();
        }
    }

    fn stop(&self) {
        self.jobs.lock().unwrap().1 = true;
        self.cv.notify_all();
    }
}

enum Slot {
    Pending,
    Ready(TextureHandle),
    Missing,
}

/// Where the cursor is on a game's page.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Spot {
    Button(usize),
    Shot(usize),
    /// Below the screenshots: the full description and requirements, scrolled.
    Info,
}

struct Page {
    id: String,
    spot: Spot,
    /// A screenshot full screen.
    full: Option<usize>,
    since: Instant,
    /// How far the full description is scrolled, and how far it can go (in steps).
    scroll: usize,
    max: usize,
}

impl Page {
    fn new(id: String) -> Page {
        Page { id, spot: Spot::Button(0), full: None, since: Instant::now(), scroll: 0, max: 0 }
    }
}

pub struct Store {
    pub shop: Shop,
    queue: Arc<Queue>,
    rx: Receiver<Msg>,
    shelves: Vec<Shelf>,
    /// Lists as the shop gave them, before the lookups: they fill the shelves as games are confirmed.
    raw: Vec<(String, Vec<Item>)>,
    results: Option<(String, Vec<Item>)>,
    searching: Option<String>,
    details: HashMap<String, Option<Detail>>,
    asked: HashSet<String>,
    loading: bool,
    failed: Option<String>,
    loaded_at: Option<Instant>,
    row: usize,
    page: Option<Page>,
    images: HashMap<String, (Slot, u64)>,
    frame: u64,
    /// Every game, a page at a time (Steam and GOG).
    browse: Option<browse::Browse>,
    bgen: u64,
    cc: String,
    /// The selected game and since when (it is looked up once the selection rests).
    rest: (Option<String>, Instant),
}

const WORKERS: usize = 6;
const MAX_IMAGES: usize = 160;

impl Store {
    pub fn new(ctx: &egui::Context, shop: Shop) -> Store {
        let queue = Arc::new(Queue::default());
        let (tx, rx) = channel::<Msg>();
        let cc = country();
        for k in 0..WORKERS {
            let (q, tx, ctx, cc) = (queue.clone(), tx.clone(), ctx.clone(), cc.clone());
            let _ = std::thread::Builder::new().name(format!("store-{k}")).spawn(move || worker(shop, &q, &tx, &ctx, &cc));
        }
        Store {
            shop,
            queue,
            rx,
            shelves: Vec::new(),
            raw: Vec::new(),
            results: None,
            searching: None,
            details: HashMap::new(),
            asked: HashSet::new(),
            loading: false,
            failed: None,
            loaded_at: None,
            row: 0,
            page: None,
            images: HashMap::new(),
            frame: 0,
            browse: None,
            bgen: 0,
            cc,
            rest: (None, Instant::now()),
        }
    }

    /// The view opens: fetch the lists if there are none, or they're old.
    pub fn opened(&mut self) {
        self.page = None;
        if !self.loading && self.loaded_at.is_none_or(|t| t.elapsed() > Duration::from_secs(1800)) {
            self.loading = true;
            self.failed = None;
            self.queue.push(Job::Lists, true);
        }
    }

    pub fn search(&mut self, term: &str) {
        let term = term.trim().to_string();
        if term.is_empty() {
            return;
        }
        // Steam and GOG: Browse, searched (keeping its genre and filter).
        if browse::has_browse(self.shop) {
            let keep = self.browse.as_ref().map(|b| b.filter.clone()).unwrap_or_default();
            self.open_browse(browse::Filter { term, sort: browse::relevant(self.shop), ..keep });
            return;
        }
        self.searching = Some(term.clone());
        self.page = None;
        self.queue.push(Job::Search(term), true);
    }

    /// In Browse (for the hints).
    pub fn in_browse(&self) -> bool {
        self.browse.is_some()
    }

    /// On a game's page (for the hints).
    pub fn on_page(&self) -> bool {
        self.page.is_some()
    }

    pub fn full_screen(&self) -> bool {
        self.page.as_ref().is_some_and(|p| p.full.is_some())
    }

    fn detail(&self, id: &str) -> Option<&Detail> {
        self.details.get(id).and_then(|d| d.as_ref())
    }

    /// Owned: Some(installed).
    fn own(&self, id: &str, owned: &dyn Fn(&str) -> Option<bool>) -> Option<bool> {
        self.own_key(id, owned).map(|(_, i)| i)
    }

    /// The key the library matched the game by, and whether it is installed: its
    /// own key, else its name (GOG's store ids differ from its game ids).
    fn own_key(&self, id: &str, owned: &dyn Fn(&str) -> Option<bool>) -> Option<(String, bool)> {
        let d = &self.info(id)?;
        if !d.own_key.is_empty() {
            if let Some(i) = owned(&d.own_key) {
                return Some((d.own_key.clone(), i));
            }
        }
        let by_name = name_key(&d.name);
        owned(&by_name).map(|i| (by_name, i))
    }

    /// Look a game up (GOG: fetch its description).
    fn ask(&mut self, id: &str, front: bool) {
        if self.asked.insert(id.to_string()) {
            self.queue.push(Job::Detail(id.to_string()), front);
        }
    }

    fn take_details(&mut self, v: Vec<(String, Detail)>) {
        for (id, mut d) in v {
            // Keep a description already fetched.
            if let Some(a) = self.detail(&id).map(|o| o.about.clone()).filter(|a| !a.is_empty()) {
                d.about = a;
            }
            self.details.insert(id, Some(d));
        }
    }

    /// New lists, lookups and images. Once per frame while the view shows.
    pub fn pump(&mut self, ctx: &egui::Context) {
        self.frame += 1;
        let mut regroup = false;
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Lists(Ok((raw, known))) => {
                    self.loading = false;
                    self.loaded_at = Some(Instant::now());
                    self.take_details(known);
                    for (_, items) in &raw {
                        for it in items {
                            if !it.listed && !self.details.contains_key(&it.id) {
                                self.ask(&it.id, false);
                            }
                        }
                    }
                    self.raw = raw;
                    regroup = true;
                }
                Msg::Lists(Err(e)) => {
                    self.loading = false;
                    self.failed = Some(e);
                }
                Msg::Search(term, r) => {
                    if self.searching.as_deref() != Some(term.as_str()) {
                        continue;
                    }
                    self.searching = None;
                    match r {
                        Ok((items, known)) => {
                            self.take_details(known);
                            for it in &items {
                                if !self.details.contains_key(&it.id) {
                                    self.ask(&it.id, true);
                                }
                            }
                            self.results = Some((term, items));
                            self.row = 0;
                            regroup = true;
                        }
                        Err(e) => self.failed = Some(e),
                    }
                }
                Msg::Detail(id, d) => {
                    self.details.insert(id, d);
                    regroup = true;
                }
                Msg::About(id, about, long) => {
                    if let Some(Some(d)) = self.details.get_mut(&id) {
                        d.about = about;
                        d.long = long;
                    }
                }
                Msg::Browse(gen, r) => self.browse_page(gen, r),
                Msg::Image(url, img) => {
                    let slot = match img {
                        Some(i) => Slot::Ready(ctx.load_texture(format!("store:{url}"), i, egui::TextureOptions::LINEAR)),
                        None => Slot::Missing,
                    };
                    let used = self.images.get(&url).map_or(self.frame, |s| s.1);
                    self.images.insert(url, (slot, used));
                }
            }
        }
        if regroup {
            self.regroup();
        }
        // Forget the images not drawn for longest.
        if self.images.len() > MAX_IMAGES {
            let mut ages: Vec<(u64, String)> = self.images.iter().filter(|(_, (s, _))| !matches!(s, Slot::Pending)).map(|(k, (_, f))| (*f, k.clone())).collect();
            ages.sort();
            for (_, k) in ages.into_iter().take(self.images.len() - MAX_IMAGES * 3 / 4) {
                self.images.remove(&k);
            }
        }
    }

    /// Rebuild the shelves from the lists, keeping only confirmed games (each once per shelf).
    fn regroup(&mut self) {
        let keep = self.shelves.get(self.row).and_then(|s| s.items.get(s.sel).map(|i| (s.title.clone(), i.id.clone())));
        let mut seen = HashSet::new();
        let mut shelves = Vec::new();
        let mut lists: Vec<(String, Vec<Item>)> = Vec::new();
        if let Some((term, items)) = &self.results {
            lists.push((format!("Results for \u{201C}{term}\u{201D}"), items.clone()));
        }
        lists.extend(self.raw.iter().cloned());
        let searched = self.results.is_some();
        for (k, (title, items)) in lists.into_iter().enumerate() {
            let is_results = searched && k == 0;
            let mut v = Vec::new();
            for it in items {
                // A game from a list is shown once looked up (a game, not adult-only); from a feed, at once.
                let d = self.detail(&it.id);
                let ok = match d {
                    Some(d) => d.shown(),
                    None => it.listed,
                };
                if !ok || !seen.insert((k, it.id.clone())) {
                    continue;
                }
                let mut it = it.clone();
                if let Some(d) = d {
                    if it.capsule.is_empty() {
                        it.capsule = d.header.clone();
                    }
                    if it.name.is_empty() {
                        it.name = d.name.clone();
                    }
                }
                v.push(it);
            }
            if !v.is_empty() || is_results {
                let more = if is_results { None } else { browse::see_all(self.shop, &title) };
                shelves.push(Shelf { title, items: v, sel: 0, moved: false, more });
            }
        }
        // Browse by genre: a tile per genre, and See all.
        if browse::has_browse(self.shop) && !shelves.is_empty() {
            let items = browse::genres(self.shop).iter().enumerate().skip(1).map(|(i, (n, _))| Item { id: format!("genre:{i}"), name: (*n).to_string(), ..Default::default() }).collect();
            shelves.push(Shelf { title: "Browse by genre".into(), items, sel: 0, moved: false, more: Some(browse::Filter::default()) });
        }
        // Keep the selection where it was.
        for sh in &mut shelves {
            if let Some(old) = self.shelves.iter().find(|o| o.title == sh.title && o.moved) {
                sh.moved = true;
                let id = old.items.get(old.sel).map(|i| i.id.clone());
                sh.sel = id.and_then(|id| sh.items.iter().position(|i| i.id == id)).unwrap_or(old.sel.min(sh.items.len().saturating_sub(1)));
            }
        }
        if let Some((title, _)) = keep {
            if let Some(r) = shelves.iter().position(|s| s.title == title) {
                self.row = r;
            }
        }
        self.shelves = shelves;
        self.row = self.row.min(self.shelves.len().saturating_sub(1));
    }

    fn image(&mut self, url: &str, max: (u32, u32), front: bool) -> Option<TextureHandle> {
        if url.is_empty() {
            return None;
        }
        let frame = self.frame;
        match self.images.get_mut(url) {
            Some((Slot::Ready(t), used)) => {
                *used = frame;
                Some(t.clone())
            }
            Some((_, used)) => {
                *used = frame;
                None
            }
            None => {
                self.images.insert(url.to_string(), (Slot::Pending, frame));
                self.queue.push(Job::Image(url.to_string(), max), front);
                None
            }
        }
    }

    /// A tile's art. Newer Steam games keep their header in a hashed folder, so
    /// when the plain one is missing: the details' header, else the small capsule.
    fn tile_art(&mut self, it: &Item, max: (u32, u32), front: bool) -> Option<TextureHandle> {
        let art = self.image(&it.capsule, max, front);
        if art.is_some() || !matches!(self.images.get(&it.capsule), Some((Slot::Missing, _))) {
            return art;
        }
        match self.detail(&it.id).map(|d| d.header.clone()).filter(|h| !h.is_empty() && *h != it.capsule) {
            Some(h) => self.image(&h, max, front),
            None => self.image(&it.alt, max, front),
        }
    }

    /// What is known of a game: its details, else what its list said of it.
    fn info(&self, id: &str) -> Option<Detail> {
        if let Some(d) = self.detail(id) {
            return Some(d.clone());
        }
        let it = self.shelves.iter().flat_map(|s| s.items.iter()).chain(self.browse.iter().flat_map(|b| b.items())).find(|i| i.id == id)?;
        if it.id.starts_with("genre:") {
            return None;
        }
        let mut d = Detail { name: it.name.clone(), kind: "game".into(), price: it.price.clone().unwrap_or_default(), header: it.capsule.clone(), released: it.facts.clone(), own_key: id.to_string(), ..Default::default() };
        if self.shop == Shop::Steam {
            let art = "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps";
            d.hero = format!("{art}/{id}/library_hero.jpg");
            d.logo = format!("{art}/{id}/logo.png");
            d.link = format!("steam://store/{id}");
        }
        Some(d)
    }

    /// A game's backdrop: its hero art, else its background.
    fn backdrop(&mut self, d: &Detail) -> Option<TextureHandle> {
        if let Some(t) = self.image(&d.hero, (1920, 1080), true) {
            return Some(t);
        }
        if d.hero.is_empty() || matches!(self.images.get(&d.hero), Some((Slot::Missing, _))) {
            return self.image(&d.background, (1920, 1080), true);
        }
        None
    }

    // ----- controller -----

    pub fn nav(&mut self, n: Nav, owned: &dyn Fn(&str) -> Option<bool>) -> Out {
        let page_id = self.page.as_ref().map(|p| p.id.clone());
        let own_key = page_id.as_deref().and_then(|id| self.own_key(id, owned));
        let own = own_key.as_ref().map(|(_, i)| *i);
        let d = page_id.as_deref().and_then(|id| self.detail(id).cloned());
        if let Some(pg) = &mut self.page {
            let shots = d.as_ref().map_or(0, |d| d.shots.len());
            if let Some(f) = &mut pg.full {
                match n {
                    Nav::Left => *f = (*f + shots - 1) % shots.max(1),
                    Nav::Right => *f = (*f + 1) % shots.max(1),
                    Nav::Back | Nav::Accept | Nav::Home => pg.full = None,
                    _ => {}
                }
                if let Some(f) = pg.full {
                    pg.spot = Spot::Shot(f);
                }
                return Out::None;
            }
            let buttons = if own.is_some() { 2 } else { 1 };
            match (n, pg.spot) {
                (Nav::Left, Spot::Button(b)) => pg.spot = Spot::Button(b.saturating_sub(1)),
                (Nav::Right, Spot::Button(b)) => pg.spot = Spot::Button((b + 1).min(buttons - 1)),
                (Nav::Down, Spot::Button(_)) if shots > 0 => pg.spot = Spot::Shot(0),
                (Nav::Down, Spot::Button(_) | Spot::Shot(_)) => {
                    pg.spot = Spot::Info;
                    pg.scroll = 0;
                }
                (Nav::Down, Spot::Info) => pg.scroll = (pg.scroll + 1).min(pg.max),
                (Nav::Up, Spot::Info) if pg.scroll > 0 => pg.scroll -= 1,
                (Nav::Up, Spot::Info) => pg.spot = if shots > 0 { Spot::Shot(0) } else { Spot::Button(0) },
                (Nav::Left, Spot::Shot(i)) => pg.spot = Spot::Shot(i.saturating_sub(1)),
                (Nav::Right, Spot::Shot(i)) => pg.spot = Spot::Shot((i + 1).min(shots.saturating_sub(1))),
                (Nav::Up, Spot::Shot(_)) => pg.spot = Spot::Button(0),
                (Nav::Accept, Spot::Shot(i)) => pg.full = Some(i),
                (Nav::Accept, Spot::Button(b)) => {
                    let Some(d) = d else { return Out::None };
                    return match (own.is_some(), b) {
                        (true, 0) => Out::Library(own_key.map(|(k, _)| k).unwrap_or(d.own_key)),
                        _ => Out::Buy { name: d.name, link: d.link },
                    };
                }
                (Nav::Back, _) => self.page = None,
                (Nav::Home, _) => return Out::Close,
                (Nav::Menu, _) => return Out::Menu,
                (Nav::X, _) => return Out::Search,
                _ => {}
            }
            return Out::None;
        }
        if self.browse.is_some() {
            return self.browse_nav(n);
        }
        if self.shelves.is_empty() {
            return match n {
                Nav::Accept if self.failed.is_some() => {
                    self.loaded_at = None;
                    self.opened();
                    Out::None
                }
                Nav::X => Out::Search,
                Nav::Menu => Out::Menu,
                Nav::Back | Nav::Home => Out::Close,
                _ => Out::None,
            };
        }
        let rows = self.shelves.len();
        let sh = &mut self.shelves[self.row];
        // The See all tile is one past the games.
        let len = sh.items.len() + usize::from(sh.more.is_some());
        match n {
            Nav::Left => {
                sh.sel = sh.sel.saturating_sub(1);
                sh.moved = true;
            }
            Nav::Right => {
                sh.sel = (sh.sel + 1).min(len.saturating_sub(1));
                sh.moved = true;
            }
            Nav::Up => self.row = self.row.saturating_sub(1),
            Nav::Down => self.row = (self.row + 1).min(rows - 1),
            Nav::PrevTab => sh.sel = 0,
            Nav::NextTab => {
                sh.sel = len.saturating_sub(1);
                sh.moved = true;
            }
            Nav::Accept => match sh.items.get(sh.sel).map(|i| i.id.clone()) {
                Some(id) => self.open_tile(&id),
                None => {
                    if let Some(f) = sh.more.clone() {
                        self.open_browse(f);
                    }
                }
            },
            Nav::X => return Out::Search,
            Nav::Menu => return Out::Menu,
            Nav::Back if self.results.is_some() && self.row == 0 => {
                self.results = None;
                self.regroup();
            }
            Nav::Back | Nav::Home => return Out::Close,
            _ => {}
        }
        Out::None
    }

    /// A shelf's tile chosen: a game's page, or a genre in Browse.
    fn open_tile(&mut self, id: &str) {
        if let Some(g) = id.strip_prefix("genre:").and_then(|g| g.parse().ok()) {
            self.open_browse(browse::Filter { genre: g, ..Default::default() });
            return;
        }
        self.ask(id, true);
        self.page = Some(Page::new(id.to_string()));
    }

    // ----- drawing -----

    /// A game page is open over the store (it covers the top bar).
    pub fn covered(&self) -> bool {
        self.page.is_some()
    }

    pub fn draw(&mut self, ui: &egui::Ui, p: &Painter, screen: Rect, s: f32, active: bool, owned: &dyn Fn(&str) -> Option<bool>) -> Out {
        let ctx = ui.ctx().clone();
        self.pump(&ctx);
        let mut out = Out::None;
        let sel_id = match (&self.page, &self.browse) {
            (Some(pg), _) => Some(pg.id.clone()),
            (None, Some(b)) => b.selected().map(|i| i.id.clone()),
            (None, None) => self.shelves.get(self.row).and_then(|sh| sh.items.get(sh.sel)).map(|i| i.id.clone()),
        };

        // Backdrop: the selected game's hero art, dimmed, fading into the background.
        p.rect_filled(screen, CornerRadius::ZERO, theme::BG);
        // Look the selected game up once the selection rests (its description, logo, art).
        if self.rest.0 != sel_id {
            self.rest = (sel_id.clone(), Instant::now());
        }
        if let Some(id) = sel_id.clone() {
            let needs = self.detail(&id).is_none_or(|d| d.about.is_empty());
            if needs && !self.asked.contains(&id) && !id.starts_with("genre:") {
                if self.rest.1.elapsed() > Duration::from_millis(350) {
                    self.ask(&id, true);
                } else {
                    ctx.request_repaint_after(Duration::from_millis(360));
                }
            }
        }
        if let Some(d) = sel_id.as_deref().and_then(|id| self.info(id)) {
            if let Some(t) = self.backdrop(&d) {
                crate::image_cover(p, &t, screen, Color32::from_gray(105));
            }
        }
        let clear = Color32::from_rgba_premultiplied(0, 0, 0, 0);
        crate::hgradient(p, Rect::from_min_max(screen.min, Pos2::new(screen.left() + screen.width() * 0.65, screen.bottom())), Color32::from_rgba_premultiplied(8, 9, 13, 235), clear);
        crate::vgradient(p, Rect::from_min_max(Pos2::new(screen.left(), screen.top() + screen.height() * 0.35), screen.max), clear, Color32::from_rgba_premultiplied(8, 9, 13, 250));
        crate::vgradient(p, Rect::from_min_max(screen.min, Pos2::new(screen.right(), screen.top() + 220.0 * s)), theme::fade(theme::accent(), 0.14), clear);

        // Title and clock, as in the other views.
        let left = screen.left() + theme::MARGIN * s;
        let tr = p.text(Pos2::new(left, screen.top() + theme::BAR_Y * s), Align2::LEFT_CENTER, "Store", theme::bold(40.0 * s), Color32::WHITE);
        let shop = self.shop.name();
        let sub = if let Some(t) = &self.searching {
            format!("{shop}  \u{00B7}  Searching for \u{201C}{t}\u{201D}\u{2026}")
        } else if self.browse.is_some() {
            format!("{shop}  \u{00B7}  Browse")
        } else {
            shop.to_string()
        };
        p.text(Pos2::new(tr.right() + 18.0 * s, screen.top() + (theme::BAR_Y + 4.0) * s), Align2::LEFT_CENTER, sub, FontId::proportional(24.0 * s), theme::text_muted());

        if self.browse.is_some() {
            self.draw_browse(ui, p, screen, s, active && self.page.is_none(), owned);
            if self.page.is_some() {
                if let Some(o) = self.draw_page(ui, p, screen, s, active, owned) {
                    out = o;
                }
            }
            return out;
        }
        if self.shelves.is_empty() {
            let msg = match &self.failed {
                Some(_) => format!("Couldn't reach {}  \u{00B7}  A tries again", self.shop.title()),
                None => format!("Loading {}\u{2026}", self.shop.title()),
            };
            p.text(screen.center(), Align2::CENTER_CENTER, msg, FontId::proportional(30.0 * s), theme::text_soft());
            ctx.request_repaint_after(Duration::from_millis(250));
            return out;
        }

        self.draw_spotlight(p, screen, s, sel_id.as_deref(), owned);
        if let Some(o) = self.draw_shelves(ui, p, screen, s, active && self.page.is_none()) {
            out = o;
        }
        if self.page.is_some() {
            if let Some(o) = self.draw_page(ui, p, screen, s, active, owned) {
                out = o;
            }
        }
        if self.asked.len() > self.details.len() || self.images.values().any(|(s, _)| matches!(s, Slot::Pending)) {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        out
    }

    /// The selected game, large, above the shelves: name, price, what it is.
    fn draw_spotlight(&mut self, p: &Painter, screen: Rect, s: f32, id: Option<&str>, owned: &dyn Fn(&str) -> Option<bool>) {
        let Some(id) = id else { return };
        let Some(d) = self.info(id) else { return };
        let left = screen.left() + theme::MARGIN * s;
        let top = screen.top() + 140.0 * s;
        let max_w = screen.width() * 0.5;
        // Logo if the shop has one, else the name.
        let logo_box = Rect::from_min_size(Pos2::new(left, top), Vec2::new(max_w.min(560.0 * s), 150.0 * s));
        let bottom = match self.image(&d.logo, (800, 400), true) {
            Some(t) => crate::image_fit_left_bottom(p, &t, logo_box).bottom(),
            None => {
                let font = theme::bold(54.0 * s);
                p.text(logo_box.left_bottom(), Align2::LEFT_BOTTOM, fit(p, &d.name, &font, max_w), font, Color32::WHITE).bottom()
            }
        };
        let mut y = bottom + 30.0 * s;
        let mut x = left;
        x = price_tag(p, Pos2::new(x, y), &d.price, s, self.own(id, owned)) + 22.0 * s;
        let mut facts = Vec::new();
        if !d.genres.is_empty() {
            facts.push(d.genres.iter().take(3).cloned().collect::<Vec<_>>().join(", "));
        }
        if !d.released.is_empty() && !matches!(d.price, Price::Soon(_)) {
            facts.push(d.released.clone());
        }
        if d.controller.as_deref() == Some("full") {
            facts.push("Full controller support".into());
        }
        p.text(Pos2::new(x, y), Align2::LEFT_CENTER, facts.join("  \u{00B7}  "), FontId::proportional(22.0 * s), theme::text_soft());
        y += 34.0 * s;
        let mut job = egui::text::LayoutJob::simple(d.about.clone(), FontId::proportional(22.0 * s), theme::text_soft(), max_w);
        job.wrap.max_rows = 3;
        job.wrap.overflow_character = Some('\u{2026}');
        let g = p.layout_job(job);
        p.galley(Pos2::new(left, y), g, theme::text_soft());
    }

    /// The shelves: the current one at a fixed height, the next one below it.
    fn draw_shelves(&mut self, ui: &egui::Ui, p: &Painter, screen: Rect, s: f32, active: bool) -> Option<Out> {
        let ctx = ui.ctx().clone();
        let left = screen.left() + theme::MARGIN * s;
        let right = screen.right() - theme::MARGIN * s;
        let (tw, th, gap) = (330.0 * s, 189.0 * s, 22.0 * s);
        let shelf_h = th + 86.0 * s;
        let base = screen.top() + 520.0 * s;
        let scroll = ctx.animate_value_m(Id::unique("store-rows"), self.row as f32 * shelf_h, 0.18);
        let clip = Rect::from_min_max(Pos2::new(screen.left(), base - 20.0 * s), Pos2::new(screen.right(), screen.bottom() - 100.0 * s));
        let cp = p.with_clip_rect(clip);
        let fits = (((right - left) + gap) / (tw + gap)).floor().max(1.0) as usize;
        let mut out = None;
        let mut select = None;
        for r in 0..self.shelves.len() {
            let y = base + r as f32 * shelf_h - scroll;
            if y + shelf_h < clip.top() || y > clip.bottom() {
                continue;
            }
            let current = r == self.row;
            let (title, count, sel, more) = {
                let sh = &self.shelves[r];
                (sh.title.clone(), sh.items.len(), sh.sel, sh.more.is_some())
            };
            theme::caption(&cp, Pos2::new(left, y + 10.0 * s), &title, s);
            if count == 0 {
                cp.text(Pos2::new(left, y + 40.0 * s + th / 2.0), Align2::LEFT_CENTER, if self.searching.is_some() { "Searching\u{2026}" } else { "Nothing found  \u{00B7}  X searches again" }, FontId::proportional(24.0 * s), theme::text_soft());
                continue;
            }
            // Keep the selection on screen, sliding the row.
            let first = sel.saturating_sub(fits.saturating_sub(2)).min(count.saturating_sub(fits));
            let first = if sel < fits.saturating_sub(1) { 0 } else { first };
            let slide = ctx.animate_value_m(Id::unique(("store-shelf", self.shop, &title)), first as f32 * (tw + gap), 0.18);
            for k in 0..count + usize::from(more) {
                let x = left + k as f32 * (tw + gap) - slide;
                if x > screen.right() || x + tw < screen.left() {
                    continue;
                }
                let tile = Rect::from_min_size(Pos2::new(x, y + 32.0 * s), Vec2::new(tw, th));
                let focused = active && current && k == sel;
                if focused {
                    theme::selection(&cp, tile.expand(4.0 * s), 12.0 * s, s);
                }
                let radius = CornerRadius::same((10.0 * s) as u8);
                let clickable = active && clip.contains(tile.center());
                // See all, after the games; and the genre tiles.
                let label = if k == count { Some("See all  \u{203A}".to_string()) } else { self.shelves[r].items[k].id.starts_with("genre:").then(|| self.shelves[r].items[k].name.clone()) };
                if let Some(label) = label {
                    let fill = if focused { theme::RAISED_HI } else if k == count { Color32::from_white_alpha(14) } else { theme::fade(theme::accent(), 0.22) };
                    cp.rect_filled(tile, radius, fill);
                    cp.text(tile.center(), Align2::CENTER_CENTER, label, theme::bold(30.0 * s), if current { Color32::WHITE } else { theme::text_soft() });
                    if clickable && crate::mouse_clicked(ui, tile, Id::unique(("store-tile", r, k))) {
                        select = Some((r, k));
                    }
                    continue;
                }
                let it = self.shelves[r].items[k].clone();
                match self.tile_art(&it, (660, 380), current) {
                    Some(t) => {
                        let tp = cp.with_clip_rect(tile.intersect(clip));
                        crate::image_cover(&tp, &t, tile, if current { Color32::WHITE } else { Color32::from_gray(150) });
                    }
                    None => {
                        cp.rect_filled(tile, radius, Color32::from_white_alpha(14));
                        let font = FontId::proportional(22.0 * s);
                        cp.text(tile.center(), Align2::CENTER_CENTER, fit(&cp, &it.name, &font, tw - 30.0 * s), font, theme::text_soft());
                    }
                }
                // Discount badge in the corner.
                if let Some(Detail { price: Price::Paid { off, .. }, .. }) = self.detail(&it.id) {
                    if *off > 0 {
                        let g = cp.layout_no_wrap(format!("\u{2212}{off}%"), theme::bold(18.0 * s), theme::INK);
                        let b = Rect::from_min_size(Pos2::new(tile.right() - g.size().x - 22.0 * s, tile.top() + 10.0 * s), g.size() + Vec2::new(14.0 * s, 6.0 * s));
                        cp.rect_filled(b, theme::radius(6.0 * s), theme::GOOD);
                        cp.galley(b.min + Vec2::new(7.0 * s, 3.0 * s), g, theme::INK);
                    }
                }
                if !focused {
                    cp.rect_stroke(tile, radius, Stroke::new(1.0, Color32::from_white_alpha(18)), StrokeKind::Inside);
                }
                if active && clip.contains(tile.center()) && crate::mouse_clicked(ui, tile, Id::unique(("store-tile", r, k))) {
                    select = Some((r, k));
                }
            }
            if current && count > fits && sel < count {
                p.text(Pos2::new(right, y + 12.0 * s), Align2::RIGHT_CENTER, format!("{} of {count}", sel + 1), FontId::proportional(20.0 * s), theme::text_muted());
            }
        }
        if let Some((r, k)) = select {
            if r == self.row && self.shelves[r].sel == k {
                out = Some(Out::None);
                match self.shelves[r].items.get(k).map(|i| i.id.clone()) {
                    Some(id) => self.open_tile(&id),
                    None => {
                        if let Some(f) = self.shelves[r].more.clone() {
                            self.open_browse(f);
                        }
                    }
                }
            } else {
                self.row = r;
                self.shelves[r].sel = k;
                self.shelves[r].moved = true;
            }
        }
        out
    }

    /// A game's page: over the store, like a game's card in the library.
    fn draw_page(&mut self, ui: &egui::Ui, p: &Painter, screen: Rect, s: f32, active: bool, owned: &dyn Fn(&str) -> Option<bool>) -> Option<Out> {
        let ctx = ui.ctx().clone();
        let (id, spot, full, since) = {
            let pg = self.page.as_ref()?;
            (pg.id.clone(), pg.spot, pg.full, pg.since)
        };
        let d = self.detail(&id).cloned();
        let open = theme::ease_out((since.elapsed().as_secs_f32() / 0.18).min(1.0));
        if open < 1.0 {
            ctx.request_repaint();
        }
        let mut pp = p.clone();
        pp.set_opacity(open);
        let p = &pp;
        p.rect_filled(screen, CornerRadius::ZERO, Color32::from_rgba_premultiplied(0, 0, 0, 170));
        let w = (1480.0 * s).min(screen.width() - 120.0 * s);
        let h = (860.0 * s).min(screen.height() - 190.0 * s);
        let r = Rect::from_center_size(screen.center() - Vec2::new(0.0, 25.0 * s), Vec2::new(w, h)).translate(Vec2::new(0.0, (1.0 - open) * 36.0 * s));
        let cp = p.with_clip_rect(r);
        let bg = theme::SURFACE;
        cp.rect_filled(r, CornerRadius::same((14.0 * s) as u8), bg);
        let Some(d) = d else {
            let msg = if self.details.contains_key(&id) { format!("{} didn't send this game's page", self.shop.name()) } else { "Loading\u{2026}".into() };
            cp.text(r.center(), Align2::CENTER_CENTER, msg, FontId::proportional(28.0 * s), theme::text_soft());
            return None;
        };

        // Banner: hero art, logo or name, and a chip.
        let banner = Rect::from_min_size(r.min, Vec2::new(w, 320.0 * s));
        let art = self.backdrop(&d).or_else(|| self.image(&d.header, (660, 380), true));
        if let Some(t) = art {
            crate::image_cover(&cp, &t, banner, Color32::WHITE);
        }
        let clear = Color32::from_rgba_premultiplied(0, 0, 0, 0);
        crate::vgradient(&cp, Rect::from_min_max(Pos2::new(banner.left(), banner.center().y - 40.0 * s), banner.max), clear, bg);
        let logo_box = Rect::from_min_size(banner.min + Vec2::new(44.0 * s, 50.0 * s), Vec2::new(520.0 * s, 210.0 * s));
        match self.image(&d.logo, (800, 400), true) {
            Some(t) => {
                crate::image_fit_left_bottom(&cp, &t, logo_box);
            }
            None => {
                let font = theme::bold(50.0 * s);
                cp.text(logo_box.left_bottom(), Align2::LEFT_BOTTOM, fit(&cp, &d.name, &font, w - 120.0 * s), font, Color32::WHITE);
            }
        }
        let own_key = self.own_key(&id, owned);
        let own = own_key.as_ref().map(|(_, i)| *i);
        let shop = self.shop.name();
        let chip_text = match own {
            Some(true) => format!("{shop}  \u{00B7}  Installed"),
            Some(false) => format!("{shop}  \u{00B7}  In your library"),
            None if self.shop == Shop::Steam => "Steam Store".into(),
            None => shop.to_string(),
        };
        let gal = cp.layout_no_wrap(chip_text, FontId::proportional(20.0 * s), Color32::WHITE);
        let chip = Rect::from_min_size(Pos2::new(banner.right() - gal.size().x - 76.0 * s, banner.top() + 28.0 * s), gal.size() + Vec2::new(32.0 * s, 14.0 * s));
        cp.rect_filled(chip, CornerRadius::same((chip.height() / 2.0) as u8), Color32::from_rgba_premultiplied(8, 10, 14, 200));
        cp.galley(chip.min + Vec2::new(16.0 * s, 7.0 * s), gal, Color32::WHITE);

        // Buttons, then the price and the numbers.
        let row_y = banner.bottom() + 8.0 * s;
        let on_shop = match self.shop {
            Shop::Steam => "on Steam",
            Shop::Gog => "on GOG",
            Shop::Microsoft => "in the Store",
        };
        let page = if self.shop == Shop::Microsoft { "Store page".to_string() } else { format!("{shop} page") };
        let labels: Vec<String> = match own {
            Some(true) => vec!["Play".into(), page],
            Some(false) => vec!["Install".into(), page],
            None if matches!(d.price, Price::Free) => vec![format!("Get {on_shop}")],
            None if matches!(d.price, Price::Soon(_)) => vec![format!("Wishlist {on_shop}")],
            None if matches!(d.price, Price::None) => vec![format!("Open {on_shop}")],
            None => vec![format!("Buy {on_shop}")],
        };
        let mut x = r.left() + 44.0 * s;
        let mut click = None;
        for (b, label) in labels.iter().enumerate() {
            let font = theme::bold(28.0 * s);
            let bw = (cp.layout_no_wrap(label.clone(), font.clone(), Color32::WHITE).size().x + 64.0 * s).max(220.0 * s);
            let br = Rect::from_min_size(Pos2::new(x, row_y), Vec2::new(bw, 70.0 * s));
            let on = active && spot == Spot::Button(b);
            if on {
                theme::glow(&cp, br, 10.0 * s, s, 1.2);
            }
            let primary = b == 0;
            cp.rect_filled(br, theme::radius(10.0 * s), if on { theme::accent() } else if primary { theme::RAISED_HI } else { theme::RAISED });
            cp.text(br.center(), Align2::CENTER_CENTER, label, font, if on { theme::on_accent() } else { theme::TEXT });
            if active && crate::mouse_clicked(ui, br, Id::unique(("store-btn", b))) {
                click = Some(b);
            }
            x = br.right() + 18.0 * s;
        }
        x += 38.0 * s;
        if own.is_none() {
            x = price_tag(&cp, Pos2::new(x, row_y + 35.0 * s), &d.price, s, None) + 56.0 * s;
        }
        let mut stats: Vec<(&str, String)> = Vec::new();
        if !d.released.is_empty() {
            stats.push((if matches!(d.price, Price::Soon(_)) { "COMING" } else { "RELEASED" }, d.released.clone()));
        }
        if let Some(x) = d.stars {
            stats.push(("RATING", format!("{x:.1} / 5")));
        }
        if let Some(n) = d.reviews {
            stats.push(("REVIEWS", thousands(n)));
        }
        if let Some(m) = d.metacritic {
            stats.push(("METACRITIC", m.to_string()));
        }
        for (k, v) in &stats {
            if x > r.right() - 200.0 * s {
                break;
            }
            cp.text(Pos2::new(x, row_y + 12.0 * s), Align2::LEFT_TOP, *k, FontId::proportional(16.0 * s), theme::text_muted());
            let vr = cp.text(Pos2::new(x, row_y + 64.0 * s), Align2::LEFT_BOTTOM, v, FontId::proportional(28.0 * s), Color32::WHITE);
            x = vr.right().max(x + 150.0 * s) + 56.0 * s;
        }

        if spot == Spot::Info {
            self.draw_info(&cp, r, row_y + 70.0 * s + 30.0 * s, s, &d);
        } else {
        // About, and the details beside it.
        let area_top = row_y + 70.0 * s + 34.0 * s;
        let about_w = (w - 88.0 * s) * 0.62;
        cp.text(Pos2::new(r.left() + 44.0 * s, area_top), Align2::LEFT_TOP, theme::spaced("ABOUT"), theme::bold(15.0 * s), theme::text_muted());
        let about = if d.about.is_empty() { "\u{2026}".to_string() } else { d.about.clone() };
        let mut job = egui::text::LayoutJob::simple(about, FontId::proportional(23.0 * s), theme::text_soft(), about_w);
        job.wrap.max_rows = 4;
        job.wrap.overflow_character = Some('\u{2026}');
        cp.galley(Pos2::new(r.left() + 44.0 * s, area_top + 30.0 * s), cp.layout_job(job), theme::text_soft());
        let side_x = r.left() + 44.0 * s + about_w + 48.0 * s;
        let mut sy = area_top;
        for (k, v) in [("GENRES", d.genres.join(", ")), ("BY", d.devs.clone())] {
            if v.is_empty() {
                continue;
            }
            cp.text(Pos2::new(side_x, sy), Align2::LEFT_TOP, theme::spaced(k), theme::bold(15.0 * s), theme::text_muted());
            let font = FontId::proportional(22.0 * s);
            cp.text(Pos2::new(side_x, sy + 28.0 * s), Align2::LEFT_TOP, fit(&cp, &v, &font, r.right() - side_x - 44.0 * s), font, Color32::WHITE);
            sy += 70.0 * s;
        }

        // Screenshots along the bottom.
        let shots_top = area_top + 30.0 * s + 4.0 * 30.0 * s + 26.0 * s;
        let (sw, sh, gap) = (336.0 * s, 189.0 * s, 16.0 * s);
        if !d.shots.is_empty() && shots_top + sh < r.bottom() {
            let lx = r.left() + 44.0 * s;
            let fits = (((w - 88.0 * s) + gap) / (sw + gap)).floor().max(1.0) as usize;
            let cur = if let Spot::Shot(i) = spot { i } else { 0 };
            let first = (cur + 1).saturating_sub(fits);
            let slide = ctx.animate_value_m(Id::unique(("store-shots", &id)), first as f32 * (sw + gap), 0.15);
            let sp = cp.with_clip_rect(Rect::from_min_max(Pos2::new(r.left() + 30.0 * s, shots_top - 12.0 * s), Pos2::new(r.right() - 30.0 * s, r.bottom())));
            for (i, (thumb, _)) in d.shots.iter().enumerate() {
                let sx = lx + i as f32 * (sw + gap) - slide;
                if sx > r.right() || sx + sw < r.left() {
                    continue;
                }
                let sr = Rect::from_min_size(Pos2::new(sx, shots_top), Vec2::new(sw, sh));
                let on = active && spot == Spot::Shot(i);
                if on {
                    theme::selection(&sp, sr.expand(4.0 * s), 10.0 * s, s);
                }
                match self.image(thumb, (640, 360), false) {
                    Some(t) => crate::image_cover(&sp.with_clip_rect(sr.intersect(sp.clip_rect())), &t, sr, Color32::WHITE),
                    None => {
                        sp.rect_filled(sr, theme::radius(8.0 * s), Color32::from_white_alpha(12));
                    }
                }
                if active && crate::mouse_clicked(ui, sr, Id::unique(("store-shot", i))) {
                    if let Some(pg) = &mut self.page {
                        pg.spot = Spot::Shot(i);
                        pg.full = Some(i);
                    }
                }
            }
        }

        // More below: the full description.
        if !d.long.is_empty() || !d.minimum.is_empty() {
            let hint = cp.text(Pos2::new(r.center().x, r.bottom() - 20.0 * s), Align2::CENTER_CENTER, "More about this game", FontId::proportional(18.0 * s), theme::text_muted());
            chevron(&cp, Pos2::new(hint.right() + 16.0 * s, hint.center().y), s, theme::text_muted());
        }
        }

        // A screenshot full screen.
        if let Some(i) = full {
            p.rect_filled(screen, CornerRadius::ZERO, Color32::BLACK);
            if let Some((thumb, big)) = d.shots.get(i).cloned() {
                let t = self.image(&big, (1920, 1080), true).or_else(|| self.image(&thumb, (640, 360), true));
                if let Some(t) = t {
                    let [tw, th] = t.resolution();
                    let k = (screen.width() / tw as f32).min(screen.height() / th as f32);
                    let ir = Rect::from_center_size(screen.center(), Vec2::new(tw as f32 * k, th as f32 * k));
                    p.image(t.id(), ir, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                }
                // Load the neighbours too, so moving along is quick.
                for j in [i + 1, i + d.shots.len() - 1] {
                    if let Some((_, b)) = d.shots.get(j % d.shots.len()) {
                        self.image(b, (1920, 1080), false);
                    }
                }
                p.text(Pos2::new(screen.center().x, screen.bottom() - 40.0 * s), Align2::CENTER_CENTER, format!("{}  \u{00B7}  {} of {}", d.name, i + 1, d.shots.len()), FontId::proportional(22.0 * s), theme::text_soft());
            }
            return None;
        }

        if let Some(b) = click {
            if let Some(pg) = &mut self.page {
                pg.spot = Spot::Button(b);
            }
            return Some(match (own.is_some(), b) {
                (true, 0) => Out::Library(own_key.map(|(k, _)| k).unwrap_or_else(|| d.own_key.clone())),
                _ => Out::Buy { name: d.name.clone(), link: d.link.clone() },
            });
        }
        None
    }
}

impl Store {
    /// The full description, requirements and languages, scrolled, below a game's buttons.
    fn draw_info(&mut self, cp: &Painter, r: Rect, top: f32, s: f32, d: &Detail) {
        let step = 120.0 * s;
        let scroll = self.page.as_ref().map_or(0, |p| p.scroll);
        let ctx = cp.ctx().clone();
        let off = ctx.animate_value_m(Id::unique(("store-info", self.page.as_ref().map(|p| p.id.clone()))), scroll as f32 * step, 0.15);
        let area = Rect::from_min_max(Pos2::new(r.left(), top - 8.0 * s), Pos2::new(r.right(), r.bottom() - 16.0 * s));
        let ip = cp.with_clip_rect(area.intersect(cp.clip_rect()));
        let left = r.left() + 44.0 * s;
        let col_w = (r.width() - 88.0 * s) * 0.58;
        let side_x = left + col_w + 56.0 * s;
        let side_w = r.right() - 44.0 * s - side_x;
        let para = |p: &Painter, x: f32, y: f32, head: &str, text: &str, w: f32, size: f32| -> f32 {
            if text.is_empty() {
                return y;
            }
            p.text(Pos2::new(x, y), Align2::LEFT_TOP, theme::spaced(head), theme::bold(15.0 * s), theme::text_muted());
            let mut job = egui::text::LayoutJob::default();
            job.wrap.max_width = w;
            job.append(text, 0.0, egui::TextFormat { font_id: FontId::proportional(size * s), color: theme::text_soft(), line_height: Some(size * 1.45 * s), ..Default::default() });
            let g = p.layout_job(job);
            let h = g.size().y;
            p.galley(Pos2::new(x, y + 28.0 * s), g, theme::text_soft());
            y + 28.0 * s + h + 30.0 * s
        };
        let y0 = top - off;
        let about = if d.long.is_empty() { d.about.clone() } else { d.long.replace('\n', "\n\n") };
        let end_l = para(&ip, left, y0, "ABOUT THIS GAME", &about, col_w, 21.0);
        let mut y = y0;
        y = para(&ip, side_x, y, "MINIMUM", &d.minimum, side_w, 18.0);
        y = para(&ip, side_x, y, "RECOMMENDED", &d.recommended, side_w, 18.0);
        y = para(&ip, side_x, y, "LANGUAGES", &d.languages, side_w, 18.0);
        y = para(&ip, side_x, y, "BY", &d.devs, side_w, 18.0);
        let height = end_l.max(y) - y0;
        let max = ((height - area.height()).max(0.0) / step).ceil() as usize;
        if let Some(p) = &mut self.page {
            p.max = max;
            p.scroll = p.scroll.min(max);
        }
        if scroll < max {
            chevron(cp, Pos2::new(r.center().x, r.bottom() - 18.0 * s), s, theme::text_muted());
        }
    }
}

/// A small down arrow.
fn chevron(p: &Painter, c: Pos2, s: f32, ink: Color32) {
    let st = Stroke::new(2.0 * s, ink);
    p.line_segment([c + Vec2::new(-7.0 * s, -3.5 * s), c + Vec2::new(0.0, 3.5 * s)], st);
    p.line_segment([c + Vec2::new(7.0 * s, -3.5 * s), c + Vec2::new(0.0, 3.5 * s)], st);
}

impl Drop for Store {
    fn drop(&mut self) {
        self.queue.stop();
    }
}

/// The price (or "Free", "In library", the release date) at `pos` (left, centre). Returns its right edge.
fn price_tag(p: &Painter, pos: Pos2, price: &Price, s: f32, owned: Option<bool>) -> f32 {
    if owned.is_some() {
        return theme::pill(p, pos, "In your library", theme::bold(20.0 * s), theme::INK, theme::GOOD, s).right();
    }
    match price {
        Price::None => pos.x - 22.0 * s,
        Price::Free => p.text(pos, Align2::LEFT_CENTER, "Free", theme::bold(30.0 * s), Color32::WHITE).right(),
        Price::Soon(when) => theme::pill(p, pos, &format!("Coming {when}"), theme::bold(20.0 * s), theme::INK, theme::WARN, s).right(),
        Price::Paid { now, was, off } => {
            let mut x = pos.x;
            if *off > 0 {
                x = theme::pill(p, Pos2::new(x, pos.y), &format!("\u{2212}{off}%"), theme::bold(22.0 * s), theme::INK, theme::GOOD, s).right() + 14.0 * s;
                if let Some(w) = was {
                    let r = p.text(Pos2::new(x, pos.y), Align2::LEFT_CENTER, w, FontId::proportional(22.0 * s), theme::text_muted());
                    p.line_segment([Pos2::new(r.left(), r.center().y + 1.0 * s), Pos2::new(r.right(), r.center().y + 1.0 * s)], Stroke::new(1.5 * s, theme::text_muted()));
                    x = r.right() + 12.0 * s;
                }
            }
            p.text(Pos2::new(x, pos.y), Align2::LEFT_CENTER, now, theme::bold(30.0 * s), Color32::WHITE).right()
        }
    }
}

fn thousands(n: u64) -> String {
    let t = n.to_string();
    let mut out = String::new();
    for (i, c) in t.chars().enumerate() {
        if i > 0 && (t.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

// ----- the workers -----

fn worker(shop: Shop, q: &Queue, tx: &Sender<Msg>, ctx: &egui::Context, cc: &str) {
    while let Some(job) = q.pop() {
        let msg = match (shop, job) {
            (_, Job::Image(url, max)) => Msg::Image(url.clone(), image(&url, max)),
            (Shop::Steam, Job::Lists) => Msg::Lists(steam::lists(cc).map(|l| (l, Vec::new()))),
            (shop, Job::Browse(f, from, gen)) => Msg::Browse(gen, browse::fetch(shop, &f, from, cc)),
            (Shop::Steam, Job::Search(t)) => {
                let r = steam::search(&t, cc).map(|v| (v, Vec::new()));
                Msg::Search(t, r)
            }
            (Shop::Steam, Job::Detail(id)) => {
                let d = id.parse().ok().and_then(|n| steam::details(n, cc));
                Msg::Detail(id, d)
            }
            (Shop::Gog, Job::Lists) => Msg::Lists(gog::lists(cc)),
            (Shop::Gog, Job::Search(t)) => {
                let r = gog::search(&t, cc);
                Msg::Search(t, r)
            }
            (Shop::Gog, Job::Detail(id)) => {
                let (a, l) = gog::about(&id).unwrap_or_default();
                Msg::About(id, a, l)
            }
            (Shop::Microsoft, Job::Lists) => Msg::Lists(ms::lists(cc).map(|l| (l, Vec::new()))),
            (Shop::Microsoft, Job::Search(t)) => {
                let r = ms::search(&t, cc).map(|v| (v, Vec::new()));
                Msg::Search(t, r)
            }
            (Shop::Microsoft, Job::Detail(id)) => {
                let d = ms::details(&id, cc);
                Msg::Detail(id, d)
            }
        };
        if tx.send(msg).is_err() {
            break;
        }
        ctx.request_repaint();
    }
}

fn get_json(url: &str) -> Option<Value> {
    let body = crate::launchers::art::get(url)?;
    serde_json::from_slice(&body).ok()
}

/// A game's name as a key for matching it with the library: "name:" and its letters and digits, lower case.
pub fn name_key(name: &str) -> String {
    let n: String = name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
    format!("name:{n}")
}

fn st(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

fn encode(t: &str) -> String {
    let mut out = String::new();
    for b in t.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Requirements as lines, without their "Minimum:" heading.
fn requirements(v: &Value) -> String {
    lines(&st(v)).into_iter().filter(|l| !l.ends_with(':') || l.contains(' ')).filter(|l| !matches!(l.as_str(), "Minimum:" | "Recommended:")).collect::<Vec<_>>().join("\n")
}

/// Paragraphs joined for the page, footnotes left out, at most about 6,000 characters.
fn long_text(lines: &[String]) -> String {
    let mut out = String::new();
    for l in lines.iter().filter(|l| !l.starts_with('*') && l.contains(' ')) {
        if out.len() > 6000 {
            break;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(l);
    }
    out
}

/// Store descriptions carry HTML: tags out, entities decoded, white space collapsed.
fn plain(t: &str) -> String {
    lines(t).join(" ")
}

/// The text of some HTML, a line per paragraph (or line break).
fn lines(t: &str) -> Vec<String> {
    let mut out = String::with_capacity(t.len());
    let mut in_tag = false;
    let mut tag = String::new();
    for c in t.chars() {
        match c {
            '<' => {
                in_tag = true;
                tag.clear();
            }
            '>' => {
                in_tag = false;
                // Line and paragraph breaks become spaces.
                let n = tag.trim_start_matches('/').split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or("").to_ascii_lowercase();
                if n == "li" && !tag.starts_with('/') {
                    out.push_str("\n\u{2022} ");
                } else if matches!(n.as_str(), "br" | "p" | "li" | "h1" | "h2" | "h3" | "h4" | "div") {
                    out.push('\n');
                }
            }
            c if in_tag => tag.push(c),
            c => out.push(c),
        }
    }
    let out = out
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
        .replace("&#39;", "'")
        .replace("&#039;", "'")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
        .replace("&rsquo;", "\u{2019}")
        .replace("&mdash;", "\u{2014}")
        .replace("&ndash;", "\u{2013}")
        .replace("&hellip;", "\u{2026}");
    out.lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|l| !l.is_empty() && l != "\u{2022}").collect()
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// "2018-10-01…" or "1996.12.31" as (year, month, day).
fn ymd(t: &str) -> Option<(i32, u32, u32)> {
    let mut it = t.get(..10)?.split(['-', '.']);
    let y = it.next()?.parse().ok()?;
    let m: u32 = it.next()?.parse().ok()?;
    let d: u32 = it.next()?.parse().ok()?;
    ((1..=12).contains(&m) && (1..=31).contains(&d)).then_some((y, m, d))
}

fn date_text((y, m, d): (i32, u32, u32)) -> String {
    format!("{d} {} {y}", MONTHS[(m - 1) as usize])
}

/// Today's date (UTC).
fn today() -> (i32, u32, u32) {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    civil((secs / 86_400) as i64)
}

/// Days since 1970-01-01 as a date (Howard Hinnant's civil_from_days).
fn civil(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = (yoe + era * 400 + i64::from(m <= 2)) as i32;
    (y, m, d)
}

/// The release date as text, and whether it is still to come.
fn release(t: &str) -> (String, bool) {
    match ymd(t) {
        Some(d) => (date_text(d), d > today()),
        None => (String::new(), false),
    }
}

fn image(url: &str, (mw, mh): (u32, u32)) -> Option<ColorImage> {
    let bytes = crate::launchers::art::get(url)?;
    let img = image::load_from_memory(&bytes).ok()?;
    let img = if img.width() > mw || img.height() > mh { img.resize(mw, mh, image::imageops::FilterType::Triangle) } else { img };
    let rgba = img.to_rgba8();
    Some(ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw()))
}

/// The two-letter country Windows is set to, for prices in the right currency
/// (the shops otherwise guess from the connection).
fn country() -> String {
    use windows_sys::Win32::Globalization::GetUserDefaultGeoName;
    let mut buf = [0u16; 16];
    let n = unsafe { GetUserDefaultGeoName(buf.as_mut_ptr(), buf.len() as i32) };
    if n <= 1 {
        return String::new();
    }
    let cc = String::from_utf16_lossy(&buf[..(n - 1) as usize]);
    if cc.len() == 2 && cc.chars().all(|c| c.is_ascii_alphabetic()) { cc.to_uppercase() } else { String::new() }
}

/// Steam's public store API.
mod steam {
    use super::*;

    fn with_cc(url: String, cc: &str) -> String {
        if cc.is_empty() { url } else { format!("{url}&cc={cc}") }
    }

    /// Specials, Top sellers and Free to play from the search feed (Browse), New
    /// releases and Coming soon from Steam's own picks: no game needs looking up to show.
    pub fn lists(cc: &str) -> Result<Vec<(String, Vec<Item>)>, String> {
        let mut out = Vec::new();
        // Steam's own picks for new and upcoming games (games only, no adult titles).
        let featured = get_json(&with_cc("https://store.steampowered.com/api/featuredcategories?l=english".into(), cc));
        for title in ["Specials", "Top sellers", "New releases", "Coming soon", "Free to play"] {
            let key = match title {
                "New releases" => "new_releases",
                "Coming soon" => "coming_soon",
                _ => "",
            };
            let items: Vec<Item> = if key.is_empty() {
                let Some(f) = browse::see_all(Shop::Steam, title) else { continue };
                browse::fetch(Shop::Steam, &f, 0, cc).map(|r| r.items).unwrap_or_default()
            } else {
                featured.as_ref().and_then(|v| v[key]["items"].as_array()).into_iter().flatten()
                    .filter_map(|i| Some(Item { id: i["id"].as_u64()?.to_string(), name: st(&i["name"]), capsule: st(&i["large_capsule_image"]), listed: true, ..Default::default() }))
                    .collect()
            };
            if !items.is_empty() {
                out.push((title.to_string(), items.into_iter().take(20).collect()));
            }
        }
        if out.is_empty() {
            return Err("Couldn't reach the Steam Store".into());
        }
        Ok(out)
    }

    pub fn search(term: &str, cc: &str) -> Result<Vec<Item>, String> {
        let url = with_cc(format!("https://store.steampowered.com/api/storesearch/?term={}&l=english", encode(term)), cc);
        let v = get_json(&url).ok_or("Couldn't reach the Steam Store")?;
        Ok(v["items"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter(|i| i["type"].as_str() == Some("app"))
                    .filter_map(|i| Some(Item { id: i["id"].as_u64()?.to_string(), name: st(&i["name"]), ..Default::default() }))
                    .collect()
            })
            .unwrap_or_default())
    }

    pub fn details(id: u32, cc: &str) -> Option<Detail> {
        let v = get_json(&with_cc(format!("https://store.steampowered.com/api/appdetails?appids={id}&l=english"), cc))?;
        parse_detail(id, &v[id.to_string()])
    }

    pub fn parse_detail(id: u32, e: &Value) -> Option<Detail> {
        if e["success"].as_bool() != Some(true) {
            return None;
        }
        let d = &e["data"];
        let soon = d["release_date"]["coming_soon"].as_bool() == Some(true);
        let released = st(&d["release_date"]["date"]);
        let price = if soon {
            Price::Soon(if released.is_empty() { "soon".into() } else { released.clone() })
        } else if d["is_free"].as_bool() == Some(true) {
            Price::Free
        } else if d["price_overview"].is_object() {
            let po = &d["price_overview"];
            let off = po["discount_percent"].as_u64().unwrap_or(0) as u8;
            Price::Paid { now: st(&po["final_formatted"]), was: (off > 0).then(|| st(&po["initial_formatted"])), off }
        } else {
            Price::None
        };
        let ids: Vec<u64> = d["content_descriptors"]["ids"].as_array().map(|a| a.iter().filter_map(|x| x.as_u64()).collect()).unwrap_or_default();
        let art = "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps";
        Some(Detail {
            name: st(&d["name"]),
            kind: st(&d["type"]),
            about: plain(&st(&d["short_description"])),
            genres: d["genres"].as_array().map(|a| a.iter().map(|g| st(&g["description"])).filter(|g| !g.is_empty()).collect()).unwrap_or_default(),
            devs: d["developers"].as_array().map(|a| a.iter().map(st).collect::<Vec<_>>().join(", ")).unwrap_or_default(),
            released,
            price,
            header: st(&d["header_image"]),
            hero: format!("{art}/{id}/library_hero.jpg"),
            background: st(&d["background_raw"]),
            logo: format!("{art}/{id}/logo.png"),
            shots: d["screenshots"].as_array().map(|a| a.iter().map(|x| (st(&x["path_thumbnail"]), st(&x["path_full"]))).filter(|(t, _)| !t.is_empty()).collect()).unwrap_or_default(),
            metacritic: d["metacritic"]["score"].as_u64().map(|m| m as u32),
            stars: None,
            reviews: d["recommendations"]["total"].as_u64(),
            controller: d["controller_support"].as_str().map(str::to_string),
            // Steam's content descriptors: 3 adult-only sexual content, 4 frequent nudity or sexual content.
            adult: ids.contains(&3) || ids.contains(&4),
            long: long_text(&lines(&st(&d["about_the_game"]))),
            minimum: requirements(&d["pc_requirements"]["minimum"]),
            recommended: requirements(&d["pc_requirements"]["recommended"]),
            languages: {
                let l = plain(&st(&d["supported_languages"]));
                l.split("languages with full audio").next().unwrap_or("").replace('*', "").trim().to_string()
            },
            link: format!("steam://store/{id}"),
            own_key: id.to_string(),
        })
    }
}

/// GOG's public catalog: its lists carry nearly everything but the description.
mod gog {
    use super::*;

    fn catalog(query: &str, cc: &str) -> Option<Value> {
        catalog_raw(query, 24, cc)
    }

    /// A page of GOG's catalog.
    pub fn catalog_raw(query: &str, limit: usize, cc: &str) -> Option<Value> {
        let cc = if cc.is_empty() { "US" } else { cc };
        let cur = currency(cc).map(|c| format!("&currencyCode={c}")).unwrap_or_default();
        get_json(&format!("https://catalog.gog.com/v1/catalog?limit={limit}&{query}&productType=in:game,pack&countryCode={cc}&locale=en-US{cur}"))
    }

    /// Specials, Bestsellers, New releases, Coming soon.
    pub fn lists(cc: &str) -> Result<Lists, String> {
        let mut shelves = Vec::new();
        let mut known = Vec::new();
        for (title, q) in [
            ("Specials", "order=desc:trending&discounted=eq:true"),
            ("Bestsellers", "order=desc:bestselling"),
            ("New releases", "order=desc:releaseDate&releaseStatuses=in:new-arrival"),
            ("Coming soon", "order=desc:trending&releaseStatuses=in:upcoming"),
        ] {
            let Some(v) = catalog(q, cc) else { continue };
            let (items, d) = parse(&v);
            known.extend(d);
            if !items.is_empty() {
                shelves.push((title.to_string(), items));
            }
        }
        if shelves.is_empty() {
            return Err("Couldn't reach GOG".into());
        }
        Ok((shelves, known))
    }

    pub fn search(term: &str, cc: &str) -> Result<(Vec<Item>, Vec<(String, Detail)>), String> {
        let v = catalog(&format!("query=like:{}&order=desc:score", encode(term)), cc).ok_or("Couldn't reach GOG")?;
        Ok(parse(&v))
    }

    pub fn parse(v: &Value) -> (Vec<Item>, Vec<(String, Detail)>) {
        let mut items = Vec::new();
        let mut known = Vec::new();
        for p in v["products"].as_array().into_iter().flatten() {
            let id = st(&p["id"]);
            if id.is_empty() {
                continue;
            }
            let d = detail(p);
            items.push(Item { id: id.clone(), name: d.name.clone(), capsule: d.header.clone(), listed: true, ..Default::default() });
            known.push((id, d));
        }
        (items, known)
    }

    pub fn detail(p: &Value) -> Detail {
        let (released, future) = release(&st(&p["releaseDate"]));
        let pr = &p["price"];
        let price = if future || (pr.is_null() && p["productState"].as_str() == Some("coming-soon")) {
            Price::Soon(if released.is_empty() { "soon".into() } else { released.clone() })
        } else if pr.is_object() {
            let free = pr["finalMoney"]["amount"].as_str().and_then(|a| a.parse::<f64>().ok()) == Some(0.0);
            if free {
                Price::Free
            } else {
                let off = st(&pr["discount"]).trim_start_matches('-').trim_end_matches('%').parse::<u8>().unwrap_or(0);
                Price::Paid { now: st(&pr["final"]), was: (off > 0).then(|| st(&pr["base"])), off }
            }
        } else {
            Price::None
        };
        let shots: Vec<(String, String)> = p["screenshots"].as_array().into_iter().flatten().filter_map(|s| s.as_str()).map(|s| (s.replace("{formatter}", "ggvgm"), s.replace("{formatter}", "ggvgl_2x"))).collect();
        let tags: Vec<String> = p["tags"].as_array().into_iter().flatten().map(|t| st(&t["slug"])).collect();
        let background = st(&p["galaxyBackgroundImage"]);
        let background = if background.is_empty() { shots.first().map(|s| s.1.clone()).unwrap_or_default() } else { background };
        let id = st(&p["id"]);
        Detail {
            name: st(&p["title"]),
            kind: if matches!(p["productType"].as_str(), Some("game" | "pack")) { "game".into() } else { st(&p["productType"]) },
            about: String::new(),
            genres: p["genres"].as_array().into_iter().flatten().map(|g| st(&g["name"])).filter(|g| !g.is_empty()).collect(),
            devs: p["developers"].as_array().into_iter().flatten().map(st).collect::<Vec<_>>().join(", "),
            released,
            price,
            header: st(&p["coverHorizontal"]),
            hero: String::new(),
            background,
            logo: st(&p["logo"]),
            shots,
            metacritic: None,
            stars: p["reviewsRating"].as_u64().filter(|r| *r > 0).map(|r| r as f32 / 10.0),
            reviews: p["reviewsCount"].as_u64().filter(|n| *n > 0),
            controller: None,
            adult: tags.iter().any(|t| t == "nsfw"),
            link: st(&p["storeLink"]),
            own_key: id,
            ..Default::default()
        }
    }

    /// The game's description, from its product page data.
    pub fn about(id: &str) -> Option<(String, String)> {
        let v = get_json(&format!("https://api.gog.com/products/{id}?expand=description&locale=en-US"))?;
        // Footnotes (lines starting with "*") left out.
        let text = |k: &str| lines(&st(&v["description"][k])).into_iter().filter(|l| !l.starts_with('*') && l.contains(' ')).collect::<Vec<_>>().join(" ");
        let lead = text("lead");
        let short = if lead.len() > 80 { lead } else { text("full") };
        Some((short.chars().take(900).collect(), long_text(&lines(&st(&v["description"]["full"])))))
    }
}

/// The currency GOG should price in for a country (it otherwise uses dollars).
fn currency(cc: &str) -> Option<&'static str> {
    const EURO: [&str; 20] = ["AT", "BE", "HR", "CY", "EE", "FI", "FR", "DE", "GR", "IE", "IT", "LV", "LT", "LU", "MT", "NL", "PT", "SK", "SI", "ES"];
    Some(match cc {
        "GB" => "GBP",
        "US" => "USD",
        "CA" => "CAD",
        "AU" => "AUD",
        "NZ" => "NZD",
        "PL" => "PLN",
        "SE" => "SEK",
        "NO" => "NOK",
        "DK" => "DKK",
        "CH" => "CHF",
        "BR" => "BRL",
        c if EURO.contains(&c) => "EUR",
        _ => return None,
    })
}

/// The Microsoft Store: Game Pass lists and the Microsoft display catalog.
mod ms {
    use super::*;

    fn market(cc: &str) -> &str {
        if cc.is_empty() { "US" } else { cc }
    }

    /// Game Pass lists (sigls), by their ids.
    const LISTS: [(&str, &str); 4] = [
        ("Popular on Game Pass", "a884932a-f02b-40c8-a903-a008c23b1df1"),
        ("Recently added to Game Pass", "f13cf6b4-57e6-4459-89df-6aec18cf0538"),
        ("Coming to Game Pass", "095bda36-f5cd-43f2-9ee1-0a72f371fb96"),
        ("Leaving Game Pass soon", "393f05bf-e596-4ef6-9487-6d4fa0eab987"),
    ];

    pub fn lists(cc: &str) -> Result<Vec<(String, Vec<Item>)>, String> {
        let m = market(cc);
        let mut out = Vec::new();
        for (title, id) in LISTS {
            let Some(v) = get_json(&format!("https://catalog.gamepass.com/sigls/v2?id={id}&language=en-gb&market={m}")) else { continue };
            let items: Vec<Item> = v.as_array().into_iter().flatten().filter_map(|x| x["id"].as_str()).take(24).map(|id| Item { id: id.to_string(), ..Default::default() }).collect();
            if !items.is_empty() {
                out.push((title.to_string(), items));
            }
        }
        if out.is_empty() {
            return Err("Couldn't reach the Microsoft Store".into());
        }
        Ok(out)
    }

    pub fn search(term: &str, cc: &str) -> Result<Vec<Item>, String> {
        let m = market(cc);
        let url = format!("https://displaycatalog.mp.microsoft.com/v7.0/productFamilies/autosuggest?market={m}&languages=en-{m},en-US&query={}&productFamilyNames=Games", encode(term));
        let v = get_json(&url).ok_or("Couldn't reach the Microsoft Store")?;
        let mut seen = HashSet::new();
        Ok(v["Results"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|r| r["Products"].as_array().into_iter().flatten())
            .filter(|p| p["Type"].as_str() == Some("Game"))
            .filter_map(|p| p["ProductId"].as_str())
            .filter(|id| seen.insert(id.to_string()))
            .map(|id| Item { id: id.to_string(), ..Default::default() })
            .collect())
    }

    pub fn details(id: &str, cc: &str) -> Option<Detail> {
        let m = market(cc);
        let v = get_json(&format!("https://displaycatalog.mp.microsoft.com/v7.0/products?bigIds={id}&market={m}&languages=en-{m},en-US"))?;
        parse_detail(&v["Products"][0], cc)
    }

    fn img(u: &str, w: u32) -> String {
        if u.is_empty() {
            return String::new();
        }
        let u = if u.starts_with("//") { format!("https:{u}") } else { u.to_string() };
        format!("{u}?w={w}")
    }

    fn money(code: &str, x: f64) -> String {
        match code {
            "GBP" => format!("\u{00A3}{x:.2}"),
            "USD" | "CAD" | "AUD" | "NZD" => format!("${x:.2}"),
            "EUR" => format!("{x:.2}\u{00A0}\u{20AC}"),
            c => format!("{c} {x:.2}"),
        }
    }

    pub fn parse_detail(p: &Value, _cc: &str) -> Option<Detail> {
        let id = p["ProductId"].as_str()?.to_string();
        let lp = &p["LocalizedProperties"][0];
        let images: Vec<&Value> = lp["Images"].as_array().map(|a| a.iter().collect()).unwrap_or_default();
        let pick = |kinds: &[&str]| kinds.iter().find_map(|k| images.iter().find(|i| i["ImagePurpose"].as_str() == Some(k)).map(|i| st(&i["Uri"]))).unwrap_or_default();
        let mk = &p["MarketProperties"][0];
        let (released, future) = release(&st(&mk["OriginalReleaseDate"]));
        // The price to buy it, if it can be bought.
        let buy = p["DisplaySkuAvailabilities"].as_array().into_iter().flatten().flat_map(|s| s["Availabilities"].as_array().into_iter().flatten()).find(|a| a["Actions"].as_array().is_some_and(|x| x.iter().any(|x| x.as_str() == Some("Purchase"))));
        let price = if future {
            Price::Soon(released.clone())
        } else if let Some(a) = buy {
            let pr = &a["OrderManagementData"]["Price"];
            let (list, msrp) = (pr["ListPrice"].as_f64().unwrap_or(0.0), pr["MSRP"].as_f64().unwrap_or(0.0));
            let code = st(&pr["CurrencyCode"]);
            if list <= 0.0 {
                Price::Free
            } else {
                let off = if msrp > list { ((1.0 - list / msrp) * 100.0).round() as u8 } else { 0 };
                Price::Paid { now: money(&code, list), was: (off > 0).then(|| money(&code, msrp)), off }
            }
        } else {
            Price::None
        };
        let usage = mk["UsageData"].as_array().and_then(|a| a.iter().find(|u| u["AggregateTimeSpan"].as_str() == Some("AllTime")));
        let count = usage.and_then(|u| u["RatingCount"].as_u64()).filter(|n| *n > 0);
        let about = {
            let short = st(&lp["ShortDescription"]);
            if short.is_empty() { st(&lp["ProductDescription"]).chars().take(900).collect() } else { short }
        };
        let dev = st(&lp["DeveloperName"]);
        let shots = images.iter().filter(|i| i["ImagePurpose"].as_str() == Some("Screenshot")).map(|i| (img(&st(&i["Uri"]), 640), img(&st(&i["Uri"]), 1920))).collect();
        Some(Detail {
            name: st(&lp["ProductTitle"]),
            kind: st(&p["ProductType"]).to_lowercase(),
            about: about.split_whitespace().collect::<Vec<_>>().join(" "),
            genres: [st(&p["Properties"]["Category"])].into_iter().filter(|c| !c.is_empty()).collect(),
            devs: if dev.is_empty() { st(&lp["PublisherName"]) } else { dev },
            released,
            price,
            header: img(&pick(&["TitledHeroArt", "SuperHeroArt", "Hero", "BoxArt"]), 660),
            hero: img(&pick(&["SuperHeroArt", "Hero", "TitledHeroArt"]), 1920),
            background: img(&pick(&["TitledHeroArt", "BoxArt"]), 1920),
            logo: String::new(),
            shots,
            metacritic: None,
            stars: count.and(usage.and_then(|u| u["AverageRating"].as_f64())).map(|x| x as f32),
            reviews: count,
            controller: None,
            long: lines(&st(&lp["ProductDescription"]).replace("\r\n", "<br>").replace('\n', "<br>")).join("\n"),
            adult: false,
            link: format!("ms-windows-store://pdp/?productid={id}"),
            own_key: st(&p["Properties"]["PackageFamilyName"]),
            ..Default::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_steam_data() {
        let d: Value = serde_json::from_str(
            r#"{"success":true,"data":{"name":"Game","type":"game","short_description":"Fast &amp; <b>loud</b>","genres":[{"description":"Action"}],
            "developers":["Dev"],"release_date":{"coming_soon":false,"date":"3 Sep, 2019"},
            "price_overview":{"discount_percent":90,"initial_formatted":"£34.99","final_formatted":"£3.49"},
            "screenshots":[{"path_thumbnail":"t","path_full":"f"}],"recommendations":{"total":12345},"content_descriptors":{"ids":[2,5]}}}"#,
        )
        .unwrap();
        let d = steam::parse_detail(10, &d).unwrap();
        assert_eq!(d.about, "Fast & loud");
        assert_eq!(d.price, Price::Paid { now: "£3.49".into(), was: Some("£34.99".into()), off: 90 });
        assert!(d.shown());
        assert_eq!((d.link.as_str(), d.own_key.as_str()), ("steam://store/10", "10"));
        assert_eq!(thousands(d.reviews.unwrap()), "12,345");

        let adult: Value = serde_json::from_str(r#"{"success":true,"data":{"type":"game","content_descriptors":{"ids":[1,3]}}}"#).unwrap();
        assert!(!steam::parse_detail(1, &adult).unwrap().shown());
        let hw: Value = serde_json::from_str(r#"{"success":true,"data":{"type":"hardware"}}"#).unwrap();
        assert!(!steam::parse_detail(1, &hw).unwrap().shown());
        let soon: Value = serde_json::from_str(r#"{"success":true,"data":{"type":"game","release_date":{"coming_soon":true,"date":"2027"}}}"#).unwrap();
        assert_eq!(steam::parse_detail(1, &soon).unwrap().price, Price::Soon("2027".into()));
        assert!(steam::parse_detail(1, &serde_json::json!({"success":false})).is_none());
    }

    #[test]
    fn reads_gog_data() {
        let v: Value = serde_json::from_str(
            r#"{"products":[{"id":"1412601690","title":"Diablo","productType":"game","releaseDate":"1996.12.31",
            "price":{"final":"£6.29","base":"£7.89","discount":"-20%","finalMoney":{"amount":"6.29"}},
            "screenshots":["https://x/a_{formatter}.jpg"],"genres":[{"name":"Action"}],"developers":["Blizzard"],
            "coverHorizontal":"h","logo":"l","galaxyBackgroundImage":"","reviewsRating":46,"reviewsCount":4922,"tags":[{"slug":"rpg"}],
            "storeLink":"https://www.gog.com/en/game/diablo"},
            {"id":"2","title":"Free","productType":"game","releaseDate":"2020.01.01","price":{"final":"£0.00","finalMoney":{"amount":"0.00"}},"tags":[{"slug":"nsfw"}]},
            {"id":"3","title":"Later","productType":"game","releaseDate":"2999.03.25","price":null}]}"#,
        )
        .unwrap();
        let (items, known) = gog::parse(&v);
        assert_eq!(items.len(), 3);
        let d = &known[0].1;
        assert_eq!(d.price, Price::Paid { now: "£6.29".into(), was: Some("£7.89".into()), off: 20 });
        assert_eq!(d.released, "31 Dec 1996");
        assert_eq!(d.shots[0], ("https://x/a_ggvgm.jpg".into(), "https://x/a_ggvgl_2x.jpg".into()));
        assert_eq!(d.background, "https://x/a_ggvgl_2x.jpg");
        assert_eq!(d.stars, Some(4.6));
        assert!(d.shown());
        assert_eq!(known[1].1.price, Price::Free);
        assert!(!known[1].1.shown());
        assert_eq!(known[2].1.price, Price::Soon("25 Mar 2999".into()));
    }

    #[test]
    fn reads_microsoft_data() {
        let p: Value = serde_json::from_str(
            r#"{"ProductId":"9PNJXVCVWD4K","ProductType":"Game","Properties":{"Category":"Racing & flying","PackageFamilyName":"Microsoft.Forza_8wekyb3d8bbwe"},
            "LocalizedProperties":[{"ProductTitle":"Forza","ShortDescription":"Seasons  change.","DeveloperName":"Playground",
              "Images":[{"ImagePurpose":"SuperHeroArt","Uri":"//img/hero"},{"ImagePurpose":"TitledHeroArt","Uri":"//img/titled"},{"ImagePurpose":"Screenshot","Uri":"//img/s1"}]}],
            "MarketProperties":[{"OriginalReleaseDate":"2018-10-01T23:00:00Z","UsageData":[{"AggregateTimeSpan":"AllTime","AverageRating":4.7,"RatingCount":253976}]}],
            "DisplaySkuAvailabilities":[{"Availabilities":[{"Actions":["Details","Purchase"],"OrderManagementData":{"Price":{"CurrencyCode":"GBP","ListPrice":19.99,"MSRP":39.99}}}]}]}"#,
        )
        .unwrap();
        let d = ms::parse_detail(&p, "GB").unwrap();
        assert!(d.shown());
        assert_eq!(d.about, "Seasons change.");
        assert_eq!(d.price, Price::Paid { now: "£19.99".into(), was: Some("£39.99".into()), off: 50 });
        assert_eq!(d.released, "1 Oct 2018");
        assert_eq!((d.hero.as_str(), d.header.as_str()), ("https://img/hero?w=1920", "https://img/titled?w=660"));
        assert_eq!(d.shots[0].1, "https://img/s1?w=1920");
        assert_eq!(d.stars, Some(4.7));
        assert_eq!(d.own_key, "Microsoft.Forza_8wekyb3d8bbwe");
        assert_eq!(d.link, "ms-windows-store://pdp/?productid=9PNJXVCVWD4K");
    }

    #[test]
    fn dates_and_text() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(20_454), (2026, 1, 1));
        assert_eq!(ymd("1996.12.31"), Some((1996, 12, 31)));
        assert_eq!(plain("<p>One</p><p>Two&#039;s<br>three</p>"), "One Two's three");
    }

    #[test]
    #[ignore]
    fn probe_shops_here() {
        let cc = country();
        let r = steam::search("hades", &cc).unwrap();
        println!("steam: {} results", r.len());
        let (l, known) = gog::lists(&cc).unwrap();
        println!("gog: {:?}", l.iter().map(|(t, v)| (t.clone(), v.len())).collect::<Vec<_>>());
        println!("gog first: {:?}", known.first().map(|(_, d)| (d.name.clone(), d.price.clone(), d.shown())));
        println!("gog about: {:?}", gog::about(&known[0].0).map(|a| (a.0.chars().take(120).collect::<String>(), a.1.len())));
        let (s, _) = gog::search("witcher", &cc).unwrap();
        println!("gog search: {}", s.len());
        let l = ms::lists(&cc).unwrap();
        println!("ms: {:?}", l.iter().map(|(t, v)| (t.clone(), v.len())).collect::<Vec<_>>());
        let d = ms::details(&l[0].1[0].id, &cc).unwrap();
        println!("ms first: {} {:?} {} shown={}", d.name, d.price, d.own_key, d.shown());
        let s = ms::search("forza", &cc).unwrap();
        println!("ms search: {}", s.len());
    }
}
