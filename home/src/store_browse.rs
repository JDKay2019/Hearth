//! Browse: every game in a shop as a grid that loads more as you go down,
//! sorted and filtered (genre; free, cheap, on sale…), and searched. Steam's
//! search-results feed and GOG's catalog give a page at a time; the Microsoft
//! Store has no public feed of everything, so it has shelves and search only.

use super::*;
use crate::theme::Motion;

/// The chips above the grid (the third, Show, is the rest).
pub const SORT: usize = 0;
pub const GENRE: usize = 1;
const SEARCH: usize = 3;
const CLEAR: usize = 4;

/// What Browse shows: indexes into `sorts`, `genres` and `shows`, and a search term.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Filter {
    pub sort: usize,
    pub genre: usize,
    pub show: usize,
    pub term: String,
}

/// The sort used for searches: Steam's Popular is its relevance order.
pub fn relevant(shop: Shop) -> usize {
    if shop == Shop::Gog { 1 } else { 0 }
}

pub fn sorts(shop: Shop) -> &'static [(&'static str, &'static str)] {
    match shop {
        Shop::Steam => &[
            ("Popular", ""),
            ("Top sellers", "filter=topsellers"),
            ("New and trending", "filter=popularnew&sort_by=Released_DESC"),
            ("Newest", "sort_by=Released_DESC"),
            ("Popular upcoming", "filter=popularcomingsoon"),
            ("Coming soon", "filter=comingsoon"),
            ("Price: low to high", "sort_by=Price_ASC"),
            ("Price: high to low", "sort_by=Price_DESC"),
            ("Name", "sort_by=Name_ASC"),
        ],
        Shop::Gog => &[
            ("Bestselling", "order=desc:bestselling"),
            ("Most relevant", "order=desc:score"),
            ("Trending", "order=desc:trending"),
            ("Newest", "order=desc:releaseDate&releaseStatuses=in:new-arrival"),
            ("Top rated", "order=desc:reviewsRating"),
            ("Biggest discount", "order=desc:discount&discounted=eq:true"),
            ("Price: low to high", "order=asc:price"),
            ("Price: high to low", "order=desc:price"),
            ("Name", "order=asc:title"),
            ("Coming soon", "order=desc:trending&releaseStatuses=in:upcoming"),
        ],
        Shop::Microsoft => &[],
    }
}

pub fn genres(shop: Shop) -> &'static [(&'static str, &'static str)] {
    match shop {
        // Steam's tag ids.
        Shop::Steam => &[
            ("All genres", ""),
            ("Action", "19"),
            ("Adventure", "21"),
            ("RPG", "122"),
            ("Strategy", "9"),
            ("Simulation", "599"),
            ("Shooter", "1663"),
            ("Racing", "699"),
            ("Sports", "701"),
            ("Fighting", "1743"),
            ("Platformer", "1625"),
            ("Puzzle", "1664"),
            ("Horror", "1667"),
            ("Survival", "1662"),
            ("Open world", "1695"),
            ("Co-op", "1685"),
            ("Indie", "492"),
            ("Casual", "597"),
        ],
        Shop::Gog => &[
            ("All genres", ""),
            ("Action", "action"),
            ("Adventure", "adventure"),
            ("RPG", "rpg"),
            ("Strategy", "strategy"),
            ("Simulation", "simulation"),
            ("Shooter", "shooter"),
            ("Racing", "racing"),
            ("Sports", "sports"),
            ("Fighting", "fighting"),
            ("Platformer", "platformer"),
            ("Puzzle", "puzzle"),
            ("Horror", "horror"),
        ],
        Shop::Microsoft => &[],
    }
}

/// "Show": price and other filters. "Under 10" is in the shop's currency.
pub fn shows(shop: Shop) -> &'static [(&'static str, &'static str)] {
    match shop {
        Shop::Steam => &[
            ("Everything", ""),
            ("Free", "maxprice=free"),
            ("Under 10", "maxprice=10"),
            ("On sale", "specials=1"),
            ("Full controller support", "controllersupport=18"),
        ],
        Shop::Gog => &[("Everything", ""), ("Free", "price=between:0,0"), ("Under 10", "price=between:0,10"), ("On sale", "discounted=eq:true")],
        Shop::Microsoft => &[],
    }
}

pub fn has_browse(shop: Shop) -> bool {
    !sorts(shop).is_empty()
}

/// The shelf's "See all": Browse set to show the same.
pub fn see_all(shop: Shop, title: &str) -> Option<Filter> {
    let f = |sort, show| Some(Filter { sort, show, ..Default::default() });
    match (shop, title) {
        (Shop::Steam, "Specials") => f(1, 3),
        (Shop::Steam, "Top sellers") => f(1, 0),
        (Shop::Steam, "New releases") => f(2, 0),
        (Shop::Steam, "Coming soon") => f(4, 0),
        (Shop::Steam, "Free to play") => f(1, 1),
        (Shop::Gog, "Specials") => f(0, 3),
        (Shop::Gog, "Bestsellers") => f(0, 0),
        (Shop::Gog, "New releases") => f(3, 0),
        (Shop::Gog, "Coming soon") => f(9, 0),
        _ => None,
    }
}

/// A label with "10" in the local currency.
fn money_label(t: &str, cc: &str) -> String {
    let sym = match cc {
        "GB" => "\u{00A3}",
        c if crate::store::currency(c) == Some("EUR") => "\u{20AC}",
        _ => "$",
    };
    t.replace("10", &format!("{sym}10"))
}

/// One page of results.
pub struct Results {
    pub items: Vec<Item>,
    pub known: Vec<(String, Detail)>,
    /// How far the next page starts (Steam counts games, GOG pages).
    pub next: usize,
    pub total: Option<usize>,
    pub more: bool,
}

pub fn fetch(shop: Shop, f: &Filter, from: usize, cc: &str) -> Result<Results, String> {
    match shop {
        Shop::Steam => steam_page(f, from, cc),
        Shop::Gog => gog_page(f, from, cc),
        Shop::Microsoft => Err("The Microsoft Store can't be browsed".into()),
    }
}

fn pick<'a>(list: &'a [(&'a str, &'a str)], i: usize) -> &'a str {
    list.get(i).map_or("", |x| x.1)
}

fn steam_page(f: &Filter, from: usize, cc: &str) -> Result<Results, String> {
    let mut q = vec!["category1=998".to_string()];
    for part in [pick(sorts(Shop::Steam), f.sort), pick(shows(Shop::Steam), f.show)] {
        if !part.is_empty() {
            q.push(part.to_string());
        }
    }
    let tag = pick(genres(Shop::Steam), f.genre);
    if !tag.is_empty() {
        q.push(format!("tags={tag}"));
    }
    if !f.term.is_empty() {
        q.push(format!("term={}", encode(&f.term)));
    }
    if !cc.is_empty() {
        q.push(format!("cc={cc}"));
    }
    let url = format!("https://store.steampowered.com/search/results/?json=1&infinite=1&l=english&start={from}&count=50&{}", q.join("&"));
    let v = get_json(&url).ok_or("Couldn't reach the Steam Store")?;
    let html = st(&v["results_html"]);
    let total = v["total_count"].as_u64().map(|n| n as usize);
    let (items, rows) = parse_steam(&html);
    let next = from + rows;
    Ok(Results { items, known: Vec::new(), next, total, more: rows > 0 && total.is_none_or(|t| next < t) })
}

fn between<'a>(s: &'a str, a: &str, b: &str) -> Option<&'a str> {
    let i = s.find(a)? + a.len();
    let j = s[i..].find(b)? + i;
    Some(&s[i..j])
}

/// The rows of Steam's search results (HTML): the games, and how many rows there were.
pub fn parse_steam(html: &str) -> (Vec<Item>, usize) {
    let mut out = Vec::new();
    let mut rows = 0;
    for row in html.split("<a href=").skip(1) {
        let Some(id) = between(row, "data-ds-appid=\"", "\"") else { continue };
        rows += 1;
        // Bundles list several ids; adult-only games carry descriptor 3 or 4.
        if id.contains(',') || id.is_empty() {
            continue;
        }
        let desc = between(row, "data-ds-descids=\"[", "]").unwrap_or("");
        if desc.split(',').any(|d| d.trim() == "3" || d.trim() == "4") {
            continue;
        }
        let name = plain(between(row, "<span class=\"title\">", "</span>").unwrap_or(""));
        // The row's own image is a tiny capsule (in a hashed folder); the plain header is wider.
        let capsule = Some(format!("https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/{id}/header.jpg"));
        let alt = between(row, "<img src=\"", "\"").unwrap_or("").to_string();
        let released = between(row, "search_released responsive_secondrow\">", "</div>").map(|t| t.trim().to_string()).unwrap_or_default();
        let reviews = between(row, "data-tooltip-html=\"", "&lt;br").unwrap_or("").to_string();
        let price = if row.contains("discount_final_price free\">") {
            Some(Price::Free)
        } else if let Some(now) = between(row, "discount_final_price\">", "<") {
            let off = between(row, "data-discount=\"", "\"").and_then(|d| d.parse::<u8>().ok()).unwrap_or(0);
            let was = between(row, "discount_original_price\">", "<").map(str::to_string);
            Some(Price::Paid { now: now.to_string(), was: if off > 0 { was } else { None }, off })
        } else if !released.is_empty() && !row.contains("discount_block") {
            Some(Price::Soon(released.clone()))
        } else {
            None
        };
        let facts = [released, reviews].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("  \u{00B7}  ");
        out.push(Item { id: id.to_string(), name, capsule: capsule.unwrap_or_default(), price, facts, alt, listed: true });
    }
    (out, rows)
}

fn gog_page(f: &Filter, page: usize, cc: &str) -> Result<Results, String> {
    let mut q = Vec::new();
    for part in [pick(sorts(Shop::Gog), f.sort), pick(shows(Shop::Gog), f.show)] {
        if !part.is_empty() {
            q.push(part.to_string());
        }
    }
    let g = pick(genres(Shop::Gog), f.genre);
    if !g.is_empty() {
        q.push(format!("genres=in:{g}"));
    }
    if !f.term.is_empty() {
        q.push(format!("query=like:{}", encode(&f.term)));
    }
    q.push(format!("page={}", page + 1));
    let v = gog::catalog_raw(&q.join("&"), 48, cc).ok_or("Couldn't reach GOG")?;
    let (mut items, known) = gog::parse(&v);
    // Demos are left out unless searched for.
    if f.term.is_empty() {
        items.retain(|i| !i.name.ends_with(" Demo"));
    }
    for it in &mut items {
        if let Some((_, d)) = known.iter().find(|(id, _)| *id == it.id) {
            it.price = Some(d.price.clone());
            it.facts = [d.released.clone(), d.stars.map(|x| format!("{x:.1} / 5")).unwrap_or_default()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("  \u{00B7}  ");
        }
    }
    let pages = v["pages"].as_u64().unwrap_or(0) as usize;
    Ok(Results { items, known, next: page + 1, total: v["productCount"].as_u64().map(|n| n as usize), more: page + 1 < pages })
}

#[derive(Clone, Copy, PartialEq)]
enum Focus {
    Grid,
    Chip(usize),
}

pub struct Browse {
    pub filter: Filter,
    items: Vec<Item>,
    seen: HashSet<String>,
    total: Option<usize>,
    loading: bool,
    more: bool,
    next: usize,
    pub gen: u64,
    failed: bool,
    sel: usize,
    sel_at: Instant,
    cols: usize,
    focus: Focus,
    /// A chip's list open: (chip, highlighted option).
    list: Option<(usize, usize)>,
}

impl Browse {
    fn new(filter: Filter, gen: u64) -> Browse {
        Browse {
            filter,
            items: Vec::new(),
            seen: HashSet::new(),
            total: None,
            loading: false,
            more: true,
            next: 0,
            gen,
            failed: false,
            sel: 0,
            sel_at: Instant::now(),
            cols: 1,
            focus: Focus::Grid,
            list: None,
        }
    }

    pub fn items(&self) -> impl Iterator<Item = &Item> {
        self.items.iter()
    }

    pub fn selected(&self) -> Option<&Item> {
        if self.focus != Focus::Grid {
            return None;
        }
        self.items.get(self.sel)
    }
}

impl Store {
    pub fn open_browse(&mut self, f: Filter) {
        self.bgen += 1;
        self.browse = Some(Browse::new(f, self.bgen));
        self.page = None;
        self.browse_more();
    }

    /// Ask for the next page, if there is one and none is on its way.
    fn browse_more(&mut self) {
        let Some(b) = &mut self.browse else { return };
        if b.loading || !b.more || b.failed {
            return;
        }
        b.loading = true;
        self.queue.push(Job::Browse(b.filter.clone(), b.next, b.gen), true);
    }

    pub(super) fn browse_page(&mut self, gen: u64, r: Result<Results, String>) {
        let Some(b) = self.browse.as_mut().filter(|b| b.gen == gen) else { return };
        b.loading = false;
        match r {
            Ok(page) => {
                b.next = page.next;
                b.more = page.more;
                b.total = page.total.or(b.total);
                let items = page.items;
                self.take_details(page.known);
                let Some(b) = &mut self.browse else { return };
                for it in items {
                    let adult = self.details.get(&it.id).and_then(|d| d.as_ref()).is_some_and(|d| d.adult);
                    if !adult && b.seen.insert(it.id.clone()) {
                        b.items.push(it);
                    }
                }
            }
            Err(_) => b.failed = true,
        }
    }

    pub(super) fn browse_nav(&mut self, n: Nav) -> Out {
        let shop = self.shop;
        let Some(b) = &mut self.browse else { return Out::None };
        if let Some((chip, pick)) = b.list {
            let len = chip_options(shop, chip, "").len();
            match n {
                Nav::Up => b.list = Some((chip, pick.saturating_sub(1))),
                Nav::Down => b.list = Some((chip, (pick + 1).min(len.saturating_sub(1)))),
                Nav::Accept => {
                    b.list = None;
                    let mut f = b.filter.clone();
                    match chip {
                        SORT => f.sort = pick,
                        GENRE => f.genre = pick,
                        _ => f.show = pick,
                    }
                    if f != b.filter {
                        self.open_browse(f);
                        if let Some(b) = &mut self.browse {
                            b.focus = Focus::Chip(chip);
                        }
                    }
                }
                Nav::Back | Nav::Home => b.list = None,
                _ => {}
            }
            return Out::None;
        }
        let chips = if b.filter.term.is_empty() { CLEAR } else { CLEAR + 1 };
        match (b.focus, n) {
            (_, Nav::X) => return Out::Search,
            (_, Nav::Menu) => return Out::Menu,
            (_, Nav::Home) => return Out::Close,
            (_, Nav::Back) => self.browse = None,
            (Focus::Chip(i), Nav::Left) => b.focus = Focus::Chip(i.saturating_sub(1)),
            (Focus::Chip(i), Nav::Right) => b.focus = Focus::Chip((i + 1).min(chips - 1)),
            (Focus::Chip(_), Nav::Down) if !b.items.is_empty() => b.focus = Focus::Grid,
            (Focus::Chip(SEARCH), Nav::Accept) => return Out::Search,
            (Focus::Chip(CLEAR), Nav::Accept) => {
                let f = Filter { term: String::new(), sort: if b.filter.sort == relevant(shop) { 0 } else { b.filter.sort }, ..b.filter.clone() };
                self.open_browse(f);
                if let Some(b) = &mut self.browse {
                    b.focus = Focus::Chip(SEARCH);
                }
            }
            (Focus::Chip(i), Nav::Accept) => {
                let cur = match i {
                    SORT => b.filter.sort,
                    GENRE => b.filter.genre,
                    _ => b.filter.show,
                };
                b.list = Some((i, cur));
            }
            (Focus::Grid, Nav::Up) if b.sel < b.cols => b.focus = Focus::Chip(0),
            (Focus::Grid, Nav::Up) => b.sel -= b.cols,
            (Focus::Grid, Nav::Down) => {
                if b.sel + b.cols < b.items.len() {
                    b.sel += b.cols;
                } else if b.sel / b.cols < b.items.len().saturating_sub(1) / b.cols {
                    b.sel = b.items.len() - 1;
                }
            }
            (Focus::Grid, Nav::Left) => b.sel = b.sel.saturating_sub(1),
            (Focus::Grid, Nav::Right) => b.sel = (b.sel + 1).min(b.items.len().saturating_sub(1)),
            (Focus::Grid, Nav::PrevTab) => b.sel = b.sel.saturating_sub(b.cols * 3),
            (Focus::Grid, Nav::NextTab) => b.sel = (b.sel + b.cols * 3).min(b.items.len().saturating_sub(1)),
            (Focus::Grid, Nav::Accept) => {
                if let Some(id) = b.items.get(b.sel).map(|i| i.id.clone()) {
                    self.ask(&id, true);
                    self.page = Some(Page::new(id));
                }
            }
            _ => {}
        }
        if let Some(b) = &mut self.browse {
            b.sel_at = Instant::now();
        }
        Out::None
    }

    /// The grid, with the chips above it and the selected game's name and price.
    pub(super) fn draw_browse(&mut self, ui: &egui::Ui, p: &Painter, screen: Rect, s: f32, active: bool, owned: &dyn Fn(&str) -> Option<bool>) {
        let ctx = ui.ctx().clone();
        let shop = self.shop;
        let cc = self.cc.clone();
        let left = screen.left() + theme::MARGIN * s;
        let right = screen.right() - theme::MARGIN * s;
        let Some(b) = &self.browse else { return };
        let filter = b.filter.clone();
        let (focus, list, sel) = (b.focus, b.list, b.sel);

        // Chips: Sort, Genre, Show, Search (and Clear search).
        let mut labels = vec![
            format!("Sort: {}", sorts(shop).get(filter.sort).map_or("", |x| x.0)),
            genres(shop).get(filter.genre).map_or("", |x| x.0).to_string(),
            money_label(shows(shop).get(filter.show).map_or("", |x| x.0), &cc),
            if filter.term.is_empty() { "Search".to_string() } else { format!("\u{201C}{}\u{201D}", filter.term) },
        ];
        if !filter.term.is_empty() {
            labels.push("Clear search".into());
        }
        let cy = screen.top() + 140.0 * s;
        let mut x = left;
        let mut chip_rects = Vec::new();
        let mut clicked_chip = None;
        for (i, l) in labels.iter().enumerate() {
            let on = active && focus == Focus::Chip(i);
            // Room for a drawn arrow on the chips that open a list.
            let text = if i < SEARCH { format!("{l}      ") } else { l.clone() };
            let (ink, fill) = if on { (theme::on_accent(), theme::accent()) } else { (theme::TEXT, Color32::from_rgba_premultiplied(30, 33, 42, 220)) };
            let r = theme::pill(p, Pos2::new(x, cy), &text, FontId::proportional(22.0 * s), ink, fill, s);
            if i < SEARCH {
                let c = Pos2::new(r.right() - 26.0 * s, cy + 1.0 * s);
                let st = Stroke::new(2.0 * s, ink);
                p.line_segment([c + Vec2::new(-6.0 * s, -3.0 * s), c + Vec2::new(0.0, 3.0 * s)], st);
                p.line_segment([c + Vec2::new(6.0 * s, -3.0 * s), c + Vec2::new(0.0, 3.0 * s)], st);
            }
            if active && list.is_none() && crate::mouse_clicked(ui, r, Id::unique(("browse-chip", i))) {
                clicked_chip = Some(i);
            }
            chip_rects.push(r);
            x = r.right() + 14.0 * s;
        }
        let b = self.browse.as_ref().unwrap();
        let count = match (b.total, b.loading && b.items.is_empty()) {
            (_, true) => "Loading\u{2026}".to_string(),
            (Some(t), _) => format!("{} games", thousands(t as u64)),
            (None, _) => format!("{} games", b.items.len()),
        };
        p.text(Pos2::new(right, cy), Align2::RIGHT_CENTER, count, FontId::proportional(20.0 * s), theme::text_muted());

        // The selected game: name, price, release date and reviews.
        let item = b.selected().cloned();
        if let Some(it) = &item {
            let ny = screen.top() + 222.0 * s;
            let font = theme::bold(36.0 * s);
            p.text(Pos2::new(left, ny), Align2::LEFT_CENTER, fit(p, &it.name, &font, screen.width() * 0.6), font, Color32::WHITE);
            let own = self.own(&it.id, owned).or_else(|| if shop == Shop::Steam { owned(&it.id) } else { None });
            let price = it.price.clone().or_else(|| self.detail(&it.id).map(|d| d.price.clone())).unwrap_or_default();
            let fx = price_tag(p, Pos2::new(left, ny + 46.0 * s), &price, s, own) + 22.0 * s;
            p.text(Pos2::new(fx, ny + 46.0 * s), Align2::LEFT_CENTER, &it.facts, FontId::proportional(22.0 * s), theme::text_soft());
        }

        // The grid.
        let b = self.browse.as_ref().unwrap();
        let (tw, gap) = (330.0 * s, 22.0 * s);
        let th = tw * 215.0 / 460.0;
        let row_h = th + 56.0 * s + gap;
        let top = screen.top() + 310.0 * s;
        let bottom = screen.bottom() - 96.0 * s;
        let cols = (((right - left) + gap) / (tw + gap)).floor().max(1.0) as usize;
        let rows_total = b.items.len().div_ceil(cols);
        let first_row = (sel / cols).saturating_sub(1);
        let scroll = ctx.animate_value_m(Id::unique(("browse-scroll", shop)), first_row as f32 * row_h, 0.18);
        let clip = Rect::from_min_max(Pos2::new(screen.left(), top - 12.0 * s), Pos2::new(screen.right(), bottom));
        let gp = p.with_clip_rect(clip);
        if b.items.is_empty() {
            let msg = if b.failed {
                format!("Couldn't reach {}  \u{00B7}  B goes back", shop.title())
            } else if b.loading || b.more {
                "Loading\u{2026}".to_string()
            } else {
                "Nothing found  \u{00B7}  try another genre or search".to_string()
            };
            p.text(Pos2::new(screen.center().x, top + 120.0 * s), Align2::CENTER_CENTER, msg, FontId::proportional(28.0 * s), theme::text_soft());
        }
        let items = b.items.clone();
        let (loading, more) = (b.loading, b.more);
        let grid_on = active && focus == Focus::Grid && list.is_none();
        let mut clicked = None;
        for (k, it) in items.iter().enumerate() {
            let (row, col) = (k / cols, k % cols);
            let y = top + row as f32 * row_h - scroll;
            if y > bottom || y + row_h < top - 12.0 * s {
                continue;
            }
            let tile = Rect::from_min_size(Pos2::new(left + col as f32 * (tw + gap), y), Vec2::new(tw, th));
            let focused = grid_on && k == sel;
            if focused {
                theme::selection(&gp, tile.expand(4.0 * s), 12.0 * s, s);
            }
            let radius = CornerRadius::same((10.0 * s) as u8);
            match self.tile_art(it, (460, 215), true) {
                Some(t) => crate::image_cover(&gp.with_clip_rect(tile.intersect(clip)), &t, tile, Color32::WHITE),
                None => {
                    gp.rect_filled(tile, radius, Color32::from_white_alpha(14));
                    let font = FontId::proportional(20.0 * s);
                    gp.text(tile.center(), Align2::CENTER_CENTER, fit(&gp, &it.name, &font, tw - 24.0 * s), font, theme::text_soft());
                }
            }
            if !focused {
                gp.rect_stroke(tile, radius, Stroke::new(1.0, Color32::from_white_alpha(18)), StrokeKind::Inside);
            }
            if let Some(Price::Paid { off, .. }) = &it.price {
                if *off > 0 {
                    let g = gp.layout_no_wrap(format!("\u{2212}{off}%"), theme::bold(18.0 * s), theme::INK);
                    let bdg = Rect::from_min_size(Pos2::new(tile.right() - g.size().x - 22.0 * s, tile.top() + 10.0 * s), g.size() + Vec2::new(14.0 * s, 6.0 * s));
                    gp.rect_filled(bdg, theme::radius(6.0 * s), theme::GOOD);
                    gp.galley(bdg.min + Vec2::new(7.0 * s, 3.0 * s), g, theme::INK);
                }
            }
            let own = if shop == Shop::Steam { owned(&it.id) } else { self.own(&it.id, owned) };
            if own.is_some() {
                let g = gp.layout_no_wrap("Owned".into(), theme::bold(16.0 * s), theme::INK);
                let bdg = Rect::from_min_size(Pos2::new(tile.left() + 10.0 * s, tile.top() + 10.0 * s), g.size() + Vec2::new(14.0 * s, 6.0 * s));
                gp.rect_filled(bdg, theme::radius(6.0 * s), theme::GOOD);
                gp.galley(bdg.min + Vec2::new(7.0 * s, 3.0 * s), g, theme::INK);
            }
            // Name and price under the art.
            let cap_y = tile.bottom() + 22.0 * s;
            let price = match &it.price {
                Some(Price::Free) => "Free".to_string(),
                Some(Price::Paid { now, .. }) => now.clone(),
                Some(Price::Soon(_)) => "Coming soon".to_string(),
                _ => String::new(),
            };
            let pr = gp.text(Pos2::new(tile.right(), cap_y), Align2::RIGHT_CENTER, &price, theme::bold(20.0 * s), if focused { Color32::WHITE } else { theme::text_soft() });
            let font = FontId::proportional(20.0 * s);
            let room = (pr.left() - tile.left() - 12.0 * s).max(40.0 * s);
            gp.text(Pos2::new(tile.left(), cap_y), Align2::LEFT_CENTER, fit(&gp, &it.name, &font, room), font, if focused { Color32::WHITE } else { theme::text_soft() });
            if active && list.is_none() && clip.contains(tile.center()) && crate::mouse_clicked(ui, tile, Id::unique(("browse-tile", k))) {
                clicked = Some(k);
            }
        }
        if loading && !items.is_empty() {
            p.text(Pos2::new(screen.center().x, bottom + 26.0 * s), Align2::CENTER_CENTER, "Loading more\u{2026}", FontId::proportional(20.0 * s), theme::text_muted());
        }

        // A chip's list.
        let mut picked = None;
        if let Some((chip, hi)) = list {
            let opts = chip_options(shop, chip, &cc);
            if let Some(cr) = chip_rects.get(chip) {
                let oh = 46.0 * s;
                let shown = opts.len().min(12);
                let first = hi.saturating_sub(shown - 1).min(opts.len() - shown);
                let w = opts.iter().map(|o| p.layout_no_wrap(o.clone(), FontId::proportional(22.0 * s), Color32::WHITE).size().x).fold(cr.width(), f32::max) + 48.0 * s;
                let panel = Rect::from_min_size(Pos2::new(cr.left(), cr.bottom() + 10.0 * s), Vec2::new(w, shown as f32 * oh + 16.0 * s));
                theme::glow(p, panel, 12.0 * s, s, 0.6);
                p.rect_filled(panel, theme::radius(12.0 * s), theme::RAISED);
                for (row, k) in (first..first + shown).enumerate() {
                    let r = Rect::from_min_size(Pos2::new(panel.left() + 8.0 * s, panel.top() + 8.0 * s + row as f32 * oh), Vec2::new(w - 16.0 * s, oh));
                    let on = k == hi;
                    if on {
                        p.rect_filled(r, theme::radius(8.0 * s), theme::accent());
                    }
                    let cur = match chip {
                        SORT => filter.sort,
                        GENRE => filter.genre,
                        _ => filter.show,
                    } == k;
                    let ink = if on { theme::on_accent() } else { theme::TEXT };
                    p.text(Pos2::new(r.left() + 16.0 * s, r.center().y), Align2::LEFT_CENTER, &opts[k], if cur { theme::bold(22.0 * s) } else { FontId::proportional(22.0 * s) }, ink);
                    if crate::mouse_clicked(ui, r, Id::unique(("browse-opt", k))) {
                        picked = Some((chip, k));
                    }
                }
            }
        }

        // Mouse.
        let Some(b) = &mut self.browse else { return };
        b.cols = cols;
        if let Some(i) = clicked_chip {
            b.focus = Focus::Chip(i);
            if i < SEARCH {
                let cur = [filter.sort, filter.genre, filter.show][i];
                b.list = Some((i, cur));
            }
        }
        if let Some(k) = clicked {
            if b.focus == Focus::Grid && b.sel == k {
                let id = items[k].id.clone();
                self.ask(&id, true);
                self.page = Some(Page::new(id));
            } else {
                b.focus = Focus::Grid;
                b.sel = k;
                b.sel_at = Instant::now();
            }
        }
        if let Some((chip, k)) = picked {
            if let Some(b) = &mut self.browse {
                b.list = Some((chip, k));
            }
            self.browse_nav(Nav::Accept);
        }
        // Near the end: the next page.
        if more && !loading && (sel / cols) + 3 >= rows_total {
            self.browse_more();
        }
    }
}

/// A chip's choices, as shown.
fn chip_options(shop: Shop, chip: usize, cc: &str) -> Vec<String> {
    let list = match chip {
        SORT => sorts(shop),
        GENRE => genres(shop),
        _ => shows(shop),
    };
    list.iter().map(|x| money_label(x.0, cc)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_steam_search_rows() {
        let html = r#"
<a href="https://store.steampowered.com/app/730/"
 data-ds-appid="730" data-ds-descids="[2,5]" class="search_result_row">
<div class="search_capsule"><img src="https://x/apps/730/abc/capsule_231x87.jpg?t=1" ></div>
<span class="title">Counter-Strike 2</span>
<div class="search_released responsive_secondrow">
  21 Aug, 2012 </div>
<span class="search_review_summary positive" data-tooltip-html="Very Positive&lt;br&gt;85%"></span>
<div class="discount_block no_discount search_discount_block"><div class="discount_prices"><div class="discount_final_price free">Free</div></div></div>
</a>
<a href="https://store.steampowered.com/app/1/" data-ds-appid="1" data-ds-descids="[]">
<span class="title">Sale &amp; Fun</span>
<div class="discount_block search_discount_block" data-price-final="349" data-discount="90"><div class="discount_pct">-90%</div><div class="discount_prices"><div class="discount_original_price">£34.99</div><div class="discount_final_price">£3.49</div></div></div>
</a>
<a href="x" data-ds-appid="2" data-ds-descids="[1,3]"><span class="title">Adult</span></a>
<a href="x" data-ds-appid="3,4"><span class="title">Bundle</span></a>"#;
        let (items, rows) = parse_steam(html);
        assert_eq!(rows, 4);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, "730");
        assert_eq!(items[0].capsule, "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/730/header.jpg");
        assert_eq!(items[0].price, Some(Price::Free));
        assert_eq!(items[0].facts, "21 Aug, 2012  \u{00B7}  Very Positive");
        assert_eq!(items[1].name, "Sale & Fun");
        assert_eq!(items[1].price, Some(Price::Paid { now: "£3.49".into(), was: Some("£34.99".into()), off: 90 }));
        assert_eq!(see_all(Shop::Gog, "Coming soon").map(|f| f.sort), Some(9));
        assert_eq!(sorts(Shop::Gog)[9].0, "Coming soon");
    }

    #[test]
    #[ignore]
    fn probe_browse_here() {
        let cc = country();
        for shop in [Shop::Steam, Shop::Gog] {
            let r = fetch(shop, &Filter { genre: 3, ..Default::default() }, 0, &cc).unwrap();
            println!("{shop:?} rpg: {} of {:?}, next {} more {}", r.items.len(), r.total, r.next, r.more);
            println!("  {:?}", r.items.iter().take(3).map(|i| (i.name.clone(), i.price.clone(), i.facts.clone())).collect::<Vec<_>>());
            let r2 = fetch(shop, &Filter { genre: 3, ..Default::default() }, r.next, &cc).unwrap();
            println!("  page 2: {} first {:?}", r2.items.len(), r2.items.first().map(|i| i.name.clone()));
            let s = fetch(shop, &Filter { term: "witcher".into(), ..Default::default() }, 0, &cc).unwrap();
            println!("  search: {} {:?}", s.items.len(), s.items.first().map(|i| i.name.clone()));
        }
    }
}
