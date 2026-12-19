//! The game list: refresh, filters and tabs, search, favourites, hide and uninstall, the game card, download and last-played text.

use super::*;
use crate::theme::Motion;

/// A GOG game Hearth is downloading (or paused, or failed).
pub(crate) fn gog_progress(g: &Game) -> Option<gog::Progress> {
    match &g.launch {
        library::Launch::Gog { id, .. } if !g.installed => gog::status(id),
        _ => None,
    }
}

/// A download in progress (a GOG game Hearth installs, or Steam
/// installing or updating): fraction done, button text, status line.
pub(crate) fn download(g: &Game) -> Option<(f32, String, String)> {
    if let library::Launch::Steam(id) = g.launch {
        if let Some(p) = steamcmd::status(id) {
            return Some((p.fraction(), steam_button(&p), steam_line(&p)));
        }
    }
    if let Some(p) = gog_progress(g) {
        let mut line = p.label();
        if p.speed > 0 {
            line += &format!(" \u{00B7} {}/s", gog::size_text(p.speed));
        }
        return Some((p.fraction(), gog_button(&p), line));
    }
    let library::Launch::Steam(id) = g.launch else { return None };
    let (done, total) = library::steam_download(id)?;
    let verb = if g.installed { "Updating" } else { "Installing" };
    if total == 0 {
        return Some((0.0, "Queued in Steam".into(), format!("{verb} with Steam \u{00B7} queued")));
    }
    let f = (done as f64 / total as f64).clamp(0.0, 1.0) as f32;
    Some((f, format!("{verb} {}%", (f * 100.0).floor() as u32), format!("{verb} with Steam \u{00B7} {} of {}", gog::size_text(done), gog::size_text(total))))
}

/// A folder short enough for a settings row: "D:\Games", or "C:\…\Steam".
pub(crate) fn short_path(p: &str) -> String {
    let mut s = p.trim_end_matches('\\').to_string();
    if let Some(c) = s.get(..1) {
        s = c.to_uppercase() + &s[1..];
    }
    if s.chars().count() <= 18 {
        return s;
    }
    let drive = s.get(..2).unwrap_or("");
    let last = s.rsplit('\\').next().unwrap_or("");
    let mut c = last.chars();
    let last: String = c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default();
    format!("{drive}\\\u{2026}\\{last}")
}

/// The card's button while SteamCMD installs a game.
pub(crate) fn steam_button(p: &steamcmd::Progress) -> String {
    let pct = (p.fraction() * 100.0).floor() as u32;
    match &p.state {
        steamcmd::State::Waiting => "Waiting".into(),
        steamcmd::State::Preparing => "Getting ready".into(),
        steamcmd::State::Downloading => format!("Installing {pct}%"),
        steamcmd::State::Verifying => format!("Checking {pct}%"),
        steamcmd::State::Finishing => "Finishing".into(),
        steamcmd::State::Paused if p.total > 0 => format!("Paused {pct}%"),
        steamcmd::State::Paused => "Paused".into(),
        steamcmd::State::Failed(_) => "Retry install".into(),
        steamcmd::State::Done => "Installed".into(),
    }
}

/// A SteamCMD install in a line: what it's doing, and how far.
pub(crate) fn steam_line(p: &steamcmd::Progress) -> String {
    let of = || format!("{} of {}", gog::size_text(p.done), gog::size_text(p.total));
    match &p.state {
        steamcmd::State::Waiting => "Waiting for the install before it".into(),
        steamcmd::State::Preparing => "Getting ready".into(),
        steamcmd::State::Downloading => format!("Installing \u{00B7} {}", of()),
        steamcmd::State::Verifying => format!("Checking files \u{00B7} {}", of()),
        steamcmd::State::Finishing => "Finishing".into(),
        steamcmd::State::Paused => "Paused \u{00B7} A resumes it".into(),
        steamcmd::State::Failed(e) => format!("Install failed: {e}"),
        steamcmd::State::Done => "Installed".into(),
    }
}

/// The card's button while a GOG game installs.
pub(crate) fn gog_button(p: &gog::Progress) -> String {
    let pct = (p.fraction() * 100.0).floor() as u32;
    match p.state {
        gog::State::Waiting => "Waiting".into(),
        gog::State::Preparing => "Getting ready".into(),
        gog::State::Downloading => format!("Installing {pct}%"),
        gog::State::Finishing => "Finishing".into(),
        gog::State::Paused => format!("Paused {pct}%"),
        gog::State::Failed(_) => "Retry install".into(),
        gog::State::Done => "Installed".into(),
    }
}

/// What `shop` knows a library game by (see `store::Detail::own_key`).
pub(crate) fn store_key(shop: store::Shop, g: &Game) -> Option<String> {
    match (shop, &g.launch) {
        (store::Shop::Steam, library::Launch::Steam(id)) => Some(id.to_string()),
        (store::Shop::Gog, library::Launch::Gog { id, .. }) => Some(id.clone()),
        (store::Shop::Microsoft, library::Launch::App { aumid }) => aumid.split('!').next().map(str::to_string),
        _ => None,
    }
}

pub(crate) fn last_played_text(g: &Game) -> String {
    if let Some((_, _, line)) = download(g) {
        return line;
    }
    if !g.installed {
        if let Some(p) = gog_progress(g) {
            let mut t = p.label();
            if p.speed > 0 {
                t += &format!(" \u{00B7} {}/s", gog::size_text(p.speed));
            }
            return t;
        }
        if matches!(g.launch, library::Launch::Gog { .. }) && gog::signed_in() {
            return "Not installed \u{00B7} A installs it".into();
        }
        if matches!(g.launch, library::Launch::Steam(_)) && steamcmd::installs_here() {
            return "Not installed \u{00B7} A installs it".into();
        }
        return format!("Not installed \u{00B7} A installs it with {}", launchers::Launcher::of(g.source).app_name());
    }
    if g.needs_update {
        return "Update required".into();
    }
    if g.last_played == 0 {
        return "Not played yet".into();
    }
    let days = system::unix_now().saturating_sub(g.last_played) / 86_400;
    match days {
        0 => "Played today".into(),
        1 => "Played yesterday".into(),
        2..=13 => format!("Played {days} days ago"),
        14..=59 => format!("Played {} weeks ago", days / 7),
        60..=729 => format!("Played {} months ago", days / 30),
        _ => format!("Played {} years ago", days / 365),
    }
}

/// The shell icon to show for a game you added (its program or app), if it is one.
pub(crate) fn own_icon_key(g: &Game) -> Option<String> {
    if g.source != library::Source::Own {
        return None;
    }
    match &g.launch {
        library::Launch::Exe { exe, .. } => Some(exe.to_string_lossy().to_string()),
        library::Launch::App { aumid } => Some(format!("shell:AppsFolder\\{aumid}")),
        _ => None,
    }
}

impl App {
    pub(crate) fn refresh(&mut self) {
        self.set_games(launchers::scan_all());
    }

    /// New full list: keep the filter and, where possible, the selected game.
    pub(crate) fn set_games(&mut self, all: Vec<Game>) {
        self.all_games = all;
        self.scan_facts();
        self.sections.set_games(self.all_games.iter().map(|g| g.name.as_str()));
        let own = self.all_games.iter().any(|g| g.source == library::Source::Own);
        self.chips = launchers::Launcher::ALL.into_iter().filter(|l| l.installed() || (*l == launchers::Launcher::Gog && gog::signed_in()) || (*l == launchers::Launcher::Own && own)).collect();
        if self.filter.is_some_and(|f| !self.chips.contains(&f)) {
            self.filter = None;
        }
        self.apply_filter();
    }

    pub(crate) fn apply_filter(&mut self) {
        let current = self.games.get(self.sel).map(|g| g.appid);
        let f = self.filter;
        // All: installed games. A launcher's tab: its installed games, then the ones you own that aren't installed.
        let favs = self.fav_tab.then(|| self.favs.clone());
        let hidden = &self.hidden;
        let (show, sort) = (self.find.show, self.find.sort);
        let store = |g: &Game| launchers::Launcher::ALL.iter().position(|l| *l == launchers::Launcher::of(g.source)).unwrap_or(99);
        let facts = lists::facts();
        let metric = |g: &Game| match sort {
            find::Sort::Played => facts.minutes(g.appid),
            find::Sort::Size => facts.size.get(&g.appid).copied().unwrap_or(0),
            _ => 0,
        };
        let (list, now) = (self.list_tab, system::unix_now());
        let cols = &self.collections;
        if self.find.searching() {
            // A search: one row of every game it finds, the best matches first.
            let q = self.find.search.clone();
            let mut found: Vec<Game> = self.all_games.iter().filter(|g| !hidden.contains(&g.appid) && find::rank(&g.name, &q).is_some()).cloned().collect();
            find::order(&mut found, sort, store, metric);
            found.sort_by_key(|g| find::rank(&g.name, &q));
            self.games = found;
        } else {
            self.games = self.all_games.iter().filter(|g| !hidden.contains(&g.appid)).filter(|g| match (&favs, f) {
                _ if list != 0 => lists::member(list, g, cols, now, &facts),
                (Some(fv), _) => fv.contains(&g.appid),
                (None, None) if self.missing_tab => !g.installed,
                (None, None) => show.wants(g, download(g).is_some()),
                (None, Some(l)) => launchers::Launcher::of(g.source) == l,
            }).cloned().collect();
            find::order(&mut self.games, sort, store, metric);
        }
        if self.recent_tab && !self.fav_tab && f.is_none() && list == 0 && !self.find.searching() {
            // Recent games: the ones played, latest first (or what's installed, if none yet).
            let mut played: Vec<Game> = self.games.iter().filter(|g| g.last_played > 0).cloned().collect();
            if !played.is_empty() {
                played.sort_by(|a, b| b.last_played.cmp(&a.last_played));
                played.truncate(RECENT_MAX);
                self.games = played;
            }
        }
        if self.missing_tab && self.games.is_empty() && !self.find.searching() {
            // Everything is installed now: back to the first row.
            self.missing_tab = false;
            self.recent_tab = true;
            self.apply_filter();
            return;
        }
        let running = self.running.load(Ordering::Relaxed);
        if let Some(i) = self.games.iter().position(|g| running != 0 && g.appid == running) {
            let g = self.games.remove(i);
            self.games.insert(0, g);
        }
        self.sel = current
            .and_then(|id| self.games.iter().position(|g| g.appid == id))
            .unwrap_or(0)
            .min(self.games.len().saturating_sub(1));
    }

    /// The home screen's rows in order, as (recent, favourites, launcher): Recent
    /// games, Favourites once there are any, All games, then each launcher.
    pub(crate) fn tabs(&self) -> Vec<Tab> {
        if self.find.searching() {
            return vec![self.cur_tab()]; // the results are the only row
        }
        let mut tabs = vec![(true, false, None, false, 0)];
        if !self.favs.is_empty() || self.fav_tab {
            tabs.push((false, true, None, false, 0));
        }
        // Your collections (once they hold a game), and the smart list being looked at.
        tabs.extend(self.collections.iter().enumerate().filter(|(i, c)| !c.ids.is_empty() || self.list_tab == lists::Collection::id(*i)).map(|(i, _)| (false, false, None, false, lists::Collection::id(i))));
        tabs.push((false, false, None, false, 0));
        if self.all_games.iter().any(|g| !g.installed && !self.hidden.contains(&g.appid)) {
            tabs.push((false, false, None, true, 0)); // games you own that are not installed: A installs
        }
        tabs.extend(self.chips.iter().copied().map(|l| (false, false, Some(l), false, 0)));
        if lists::Smart::of(self.list_tab).is_some() {
            tabs.push((false, false, None, false, self.list_tab));
        }
        tabs
    }

    pub(crate) fn cur_tab(&self) -> Tab {
        if self.list_tab != 0 {
            return (false, false, None, false, self.list_tab);
        }
        (self.recent_tab && !self.fav_tab && !self.missing_tab && self.filter.is_none(), self.fav_tab, if self.fav_tab || self.missing_tab { None } else { self.filter }, self.missing_tab && !self.fav_tab, 0)
    }

    pub(crate) fn tab_name(&self, t: Tab) -> String {
        match t {
            (_, _, _, _, l) if l != 0 => lists::list_name(l, &self.collections),
            (true, _, _, _, _) => "Recent games".into(),
            (_, true, _, _, _) => "Favourites".into(),
            (_, _, None, true, _) => "Not installed".into(),
            (_, _, None, false, _) => match self.find.show {
                find::Show::Installed => "All games".into(),
                find::Show::Everything => "All games you own".into(),
                find::Show::NotInstalled => "Not installed".into(),
            },
            (_, _, Some(l), _, _) => l.name().to_string(),
        }
    }

    /// The previous or next row (triggers wrap round; Up / Down stop at the ends).
    pub(crate) fn switch_filter(&mut self, dir: i32) {
        self.move_row(dir, true);
    }

    /// Returns false at the first or last row when not wrapping.
    pub(crate) fn move_row(&mut self, dir: i32, wrap: bool) -> bool {
        let tabs = self.tabs();
        let cur = self.cur_tab();
        let i = tabs.iter().position(|t| *t == cur).unwrap_or(0) as i32;
        let j = i + dir;
        if !wrap && (j < 0 || j >= tabs.len() as i32) {
            return false;
        }
        let j = j.rem_euclid(tabs.len() as i32) as usize;
        if let Some(g) = self.games.get(self.sel) {
            self.row_sel.insert(cur, g.appid);
        }
        (self.recent_tab, self.fav_tab, self.filter, self.missing_tab, self.list_tab) = tabs[j];
        self.sel = 0;
        self.games.clear(); // selection starts at the first game of the new row
        self.apply_filter();
        if let Some(id) = self.row_sel.get(&tabs[j]) {
            self.sel = self.games.iter().position(|g| g.appid == *id).unwrap_or(0);
        }
        true
    }

    /// Menu on a game's card: its Options.
    pub(crate) fn game_options(&mut self, appid: u32) {
        let Some(g) = self.all_games.iter().find(|g| g.appid == appid).cloned() else { return };
        let mut v = Vec::new();
        if g.source == library::Source::Own {
            if own::find(appid).is_some() {
                v.push(it("Rename", Action::GameRename));
                v.push(Item { label: "Remove from Your games".into(), action: Action::GameRemove, confirm: true });
            }
        } else         if g.installed {
            let label = if launchers::uninstalls_here(&g) { "Uninstall".to_string() } else { format!("Uninstall in {}", launchers::Launcher::of(g.source).app_name()) };
            v.push(Item { label: label.into(), action: Action::GameUninstall, confirm: true });
        }
        if let (false, library::Launch::Steam(_)) = (g.installed, &g.launch) {
            v.push(it("Install with SteamCMD", Action::GameSteamCmd));
        }
        if let library::Launch::Steam(_) = &g.launch {
            v.push(it("Controller layout", Action::GameLayout));
        }
        v.push(it("Collections  \u{203A}", Action::Open(Page::GameCollections)));
        let shots = App::shot_count(&g);
        if shots > 0 {
            v.push(Item { label: format!("Screenshots ({shots})").into(), action: Action::GameShots, confirm: false });
        }
        v.push(it("Hide game", Action::GameHide));
        v.push(it("Menu  \u{203A}", Action::Open(Page::Main)));
        v.push(it("Close", Action::Close));
        self.settings.game_pick = appid;
        self.settings.game_items = v;
        self.menu = Some(Menu::at(Page::GameOptions, 0));
    }

    /// Install (or carry on installing) a Steam game with SteamCMD.
    pub(crate) fn steamcmd_install(&mut self, id: u32, name: &str) {
        let to = self.settings.steam_dir_test.clone().or_else(|| steamcmd::library_root().map(|p| p.display().to_string())).unwrap_or_default();
        if steamcmd::status(id).is_some() {
            self.settings.steam_pick = Some((id, name.to_string()));
            self.menu = Some(Menu::at(Page::SteamDownload, 0));
        } else if self.dry_run {
            self.toast(format!("Test run: would install {name} with SteamCMD to {to}"));
        } else if !steamcmd::signed_in() {
            self.steam_sign_in();
        } else {
            steamcmd::install(id, name);
            self.toast(format!("Installing {name} with SteamCMD to {to}"));
        }
    }

    /// Take a game out of the library (Settings › Launchers › Hidden games brings it back).
    pub(crate) fn hide_game(&mut self, appid: u32) {
        let name = self.all_games.iter().find(|g| g.appid == appid).map(|g| g.name.clone()).unwrap_or_default();
        self.hidden.insert(appid);
        if !self.dry_run {
            prefs::set_hidden(&self.hidden);
        }
        self.card_last = self.card.take();
        self.apply_filter();
        self.toast(format!("{name} hidden \u{00B7} Settings \u{203A} Launchers \u{203A} Hidden games shows it again"));
    }

    pub(crate) fn uninstall_game(&mut self, appid: u32) {
        let Some(g) = self.all_games.iter().find(|g| g.appid == appid).cloned() else { return };
        if self.dry_run {
            self.toast(format!("Test run: would uninstall {}", g.name));
            return;
        }
        match launchers::uninstall(&g) {
            Ok((msg, window)) => {
                if window {
                    remote::expect_app();
                }
                self.card_last = self.card.take();
                self.toast(msg);
            }
            Err(e) => self.toast(format!("Couldn't uninstall {}: {e}", g.name)),
        }
    }

    /// Y finds games: on the home screen's game rows, with nothing open over them.
    pub(crate) fn finds(&self) -> bool {
        self.view == View::Home
            && !self.overlay
            && self.menu.is_none()
            && self.card.is_none()
            && self.top.is_none()
            && self.prompt.is_none()
            && self.sections.section == sections::Section::Games
    }

    /// Find games: the search, what All games shows, the order.
    pub(crate) fn open_find(&mut self) {
        self.settings.lib_searching = self.find.searching();
        self.settings.guide_ready = self.guide_ready();
        self.menu = Some(Menu::at(Page::Library, 0));
    }

    pub(crate) fn clear_search(&mut self) {
        self.find.search.clear();
        self.games.clear(); // back to the row's remembered game, or its first
        self.apply_filter();
        if let Some(id) = self.row_sel.get(&self.cur_tab()) {
            self.sel = self.games.iter().position(|g| g.appid == *id).unwrap_or(0);
        }
    }

    /// The search box, with the results showing behind it as you type.
    pub(crate) fn open_search(&mut self) {
        self.menu = None;
        self.find.before = self.find.search.clone();
        let text = self.find.search.clone();
        self.open_prompt(PromptKind::LibrarySearch, text);
    }

    /// While the search box is open: show what it finds.
    pub(crate) fn search_tick(&mut self) {
        // Windowed test runs: --find=<search> starts with it.
        static TRIED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if self.dry_run && !self.all_games.is_empty() && !TRIED.swap(true, Ordering::Relaxed) {
            if let Some(q) = std::env::args().find_map(|a| a.strip_prefix("--find=").map(String::from)) {
                self.find.search = q;
                self.games.clear();
                self.sel = 0;
                self.apply_filter();
            }
        }
        let Some(Prompt { kind: PromptKind::LibrarySearch, text }) = &self.prompt else { return };
        if *text != self.find.search {
            if !self.find.searching() {
                if let Some(g) = self.games.get(self.sel) {
                    self.row_sel.insert(self.cur_tab(), g.appid);
                }
            }
            self.find.search = text.clone();
            self.games.clear();
            self.sel = 0;
            self.apply_filter();
        }
    }

    /// Add a program or app to Your games (kept in memory only in test runs).
    pub(crate) fn add_own_game(&mut self, name: &str, target: &str) {
        let name = if name.trim().is_empty() { "Game" } else { name };
        if !own::add(name, target) {
            self.toast(format!("{name} is already in Your games"));
            return;
        }
        self.refresh();
        self.toast(format!("{name} added to Your games{}", if self.dry_run { " (test run: not saved)" } else { "" }));
    }

    pub(crate) fn toggle_favourite(&mut self, appid: u32) {
        let name = self.all_games.iter().find(|g| g.appid == appid).map(|g| g.name.clone()).unwrap_or_default();
        if self.favs.remove(&appid) {
            self.toast(format!("{name} removed from Favourites"));
        } else {
            self.favs.insert(appid);
            self.toast(format!("{name} added to Favourites"));
        }
        prefs::set_favourites(&self.favs);
        if self.fav_tab && self.card.is_none() {
            self.apply_filter();
            if self.games.is_empty() {
                self.fav_tab = false;
                self.apply_filter();
            }
        }
    }

    /// A on a game: its card. On an empty launcher tab, A opens the launcher.
    pub(crate) fn open_card(&mut self) {
        let Some(g) = self.games.get(self.sel).cloned() else {
            self.launch_selected();
            return;
        };
        self.card = Some(Card { appid: g.appid, info: None, rx: achievements::load(&g, self.ctx.clone()), sel: 0 });
        self.card_since = Instant::now();
    }

    pub(crate) fn card_game(&self) -> Option<Game> {
        let id = self.card.as_ref()?.appid;
        self.all_games.iter().find(|g| g.appid == id).cloned()
    }

    pub(crate) fn card_nav(&mut self, n: Nav) {
        let Some(c) = &mut self.card else { return };
        let len = c.info.as_ref().map_or(0, |i| i.achs.len());
        let appid = c.appid;
        match n {
            Nav::Back => self.card_last = self.card.take(),
            Nav::Accept if c.sel == 0 => {
                if let Some(i) = self.games.iter().position(|g| g.appid == appid) {
                    self.sel = i;
                }
                self.card = None;
                self.launch_selected();
            }
            Nav::Accept => {}
            Nav::Down => {
                if c.sel == 0 {
                    if len > 0 {
                        c.sel = 1;
                    }
                } else if c.sel + 2 <= len {
                    c.sel += 2;
                }
            }
            Nav::Up => c.sel = if c.sel >= 3 { c.sel - 2 } else { 0 },
            Nav::Left => {
                if c.sel >= 1 && (c.sel - 1) % 2 == 1 {
                    c.sel -= 1;
                }
            }
            Nav::Right => {
                if c.sel >= 1 && (c.sel - 1) % 2 == 0 && c.sel < len {
                    c.sel += 1;
                }
            }
            Nav::X => self.toggle_favourite(appid),
            Nav::Y => {} // (Menu here: see nav)
            Nav::Menu => self.game_options(appid),
            Nav::Quick => self.open_page(Page::Quick),
            Nav::Home => {
                self.card_last = self.card.take();
                self.resume_game();
            }
            Nav::PrevTab | Nav::NextTab | Nav::PrevSection | Nav::NextSection => {}
        }
    }

    /// The game card over the library.
    pub(crate) fn card_frame(&mut self, p: &Painter, screen: Rect, s: f32) {
        let Some(g) = self.card_game() else {
            self.card = None;
            return;
        };
        let Some(c) = &mut self.card else { return };
        while let Ok(i) = c.rx.try_recv() {
            c.info = Some(i);
        }
        let sel = c.sel;
        let info = c.info.clone();
        let fav = self.favs.contains(&g.appid);
        let running = self.running.load(Ordering::Relaxed) == g.appid;
        let bg = theme::SURFACE;
        let open = theme::ease_out(self.ctx.animate_bool_m(Id::unique("card-open"), !self.ghost, 0.18));
        let mut p = p.clone();
        p.set_opacity(open);
        let p = &p;
        p.rect_filled(screen, CornerRadius::ZERO, Color32::from_rgba_premultiplied(0, 0, 0, 160));
        let w = (1480.0 * s).min(screen.width() - 120.0 * s);
        let h = (860.0 * s).min(screen.height() - 190.0 * s);
        let r = Rect::from_center_size(screen.center() - Vec2::new(0.0, 25.0 * s), Vec2::new(w, h)).translate(Vec2::new(0.0, (1.0 - open) * 36.0 * s));
        let cp = p.with_clip_rect(r);
        cp.rect_filled(r, CornerRadius::same((14.0 * s) as u8), bg);

        // Banner: the game's art, its logo or name, and where it comes from.
        let banner = Rect::from_min_size(r.min, Vec2::new(w, 320.0 * s));
        if let Some(t) = self.art.get(g.appid, Kind::Hero, g.hero.as_ref()) {
            image_cover(&cp, &t, banner, Color32::WHITE);
        } else if let Some(t) = self.art.get(g.appid, Kind::Header, g.header.as_ref()) {
            image_cover(&cp, &t, banner, theme::text_muted());
        }
        let clear = Color32::from_rgba_premultiplied(0, 0, 0, 0);
        vgradient(&cp, Rect::from_min_max(Pos2::new(banner.left(), banner.center().y - 40.0 * s), banner.max), clear, bg);
        let logo_box = Rect::from_min_size(banner.min + Vec2::new(44.0 * s, 50.0 * s), Vec2::new(520.0 * s, 210.0 * s));
        match self.art.get(g.appid, Kind::Logo, g.logo.as_ref()) {
            Some(t) => {
                image_fit_left_bottom(&cp, &t, logo_box);
            }
            None => {
                cp.text(logo_box.left_bottom(), Align2::LEFT_BOTTOM, &g.name, FontId::new(50.0 * s, FontFamily::Name(BOLD.into())), Color32::WHITE);
            }
        }
        let where_ = format!("{}  \u{b7}  {}", launchers::Launcher::of(g.source).name(), if running { "Playing now" } else if g.installed { "Installed" } else { "Not installed" });
        let gal = cp.layout_no_wrap(where_, FontId::proportional(20.0 * s), Color32::WHITE);
        let chip = Rect::from_min_size(Pos2::new(banner.right() - gal.size().x - 76.0 * s, banner.top() + 28.0 * s), gal.size() + Vec2::new(32.0 * s, 14.0 * s));
        cp.rect_filled(chip, CornerRadius::same((chip.height() / 2.0) as u8), Color32::from_rgba_premultiplied(8, 10, 14, 200));
        cp.galley(chip.min + Vec2::new(16.0 * s, 7.0 * s), gal, Color32::WHITE);
        if fav {
            star(&cp, Pos2::new(chip.left() - 26.0 * s, chip.center().y), 15.0 * s, theme::WARN);
        }

        // Play and the numbers.
        let row_y = banner.bottom() + 8.0 * s;
        let play = Rect::from_min_size(Pos2::new(r.left() + 44.0 * s, row_y), Vec2::new(220.0 * s, 70.0 * s));
        if self.m.hover(play) || self.m.click(play) {
            if let Some(c) = &mut self.card {
                c.sel = 0;
            }
        }
        if self.m.click(play) {
            self.click_navs.push(Nav::Accept);
        } else if self.m.clicked && !self.m.over(r) && self.card_since.elapsed() > Duration::from_millis(300) {
            self.click_navs.push(Nav::Back);
        }
        let dl = download(&g);
        let label: String = if running { "Resume".into() } else if let Some((_, b, _)) = &dl { b.clone() } else if g.installed { "Play".into() } else { "Install".into() };
        let on = sel == 0;
        if on {
            theme::glow(&cp, play, 10.0 * s, s, 1.2);
        }
        cp.rect_filled(play, theme::radius(10.0 * s), if on { theme::accent() } else { theme::RAISED_HI });
        cp.text(play.center(), Align2::CENTER_CENTER, label, theme::bold(30.0 * s), if on { theme::on_accent() } else { theme::TEXT });
        if let Some((frac, _, _)) = &dl {
            let bar = Rect::from_min_max(Pos2::new(play.left() + 12.0 * s, play.bottom() - 8.0 * s), Pos2::new(play.right() - 12.0 * s, play.bottom() - 4.0 * s));
            cp.rect_filled(bar, CornerRadius::same(2), Color32::from_black_alpha(90));
            cp.rect_filled(Rect::from_min_size(bar.min, Vec2::new(bar.width() * *frac, bar.height())), CornerRadius::same(2), if on { theme::on_accent() } else { theme::accent() });
        }
        let loading = info.is_none();
        let minutes = info.as_ref().and_then(|i| i.minutes);
        let mut stats: Vec<(&str, String)> = vec![
            ("PLAY TIME", if loading { "\u{2026}".into() } else { minutes.filter(|m| *m > 0).map(achievements::play_text).unwrap_or_else(|| "None yet".into()) }),
            (if dl.is_some() { "DOWNLOAD" } else { "LAST PLAYED" }, {
                let t = last_played_text(&g);
                let t = t.trim_start_matches("Played ");
                let mut c = t.chars();
                match c.next() {
                    None => "Never".into(),
                    Some(f) => f.to_uppercase().chain(c).collect(),
                }
            }),
        ];
        let total = info.as_ref().map_or(0, |i| i.achs.len());
        let got = info.as_ref().map_or(0, |i| i.unlocked());
        if total > 0 {
            stats.push(("ACHIEVEMENTS", format!("{got} / {total}")));
        }
        if let Some(c) = info.as_ref().and_then(|i| i.cloud.as_ref()) {
            stats.push(("CLOUD SAVES", c.text()));
        }
        let mut x = play.right() + 56.0 * s;
        for (k, v) in &stats {
            cp.text(Pos2::new(x, play.top() + 12.0 * s), Align2::LEFT_TOP, *k, FontId::proportional(16.0 * s), theme::text_muted());
            let vr = cp.text(Pos2::new(x, play.bottom() - 6.0 * s), Align2::LEFT_BOTTOM, v, FontId::proportional(28.0 * s), Color32::WHITE);
            let mut right = vr.right();
            if *k == "ACHIEVEMENTS" {
                let bar = Rect::from_min_size(Pos2::new(vr.right() + 16.0 * s, vr.center().y - 3.0 * s), Vec2::new(110.0 * s, 6.0 * s));
                cp.rect_filled(bar, CornerRadius::same(3), Color32::from_gray(50));
                let f = got as f32 / total.max(1) as f32;
                cp.rect_filled(Rect::from_min_size(bar.min, Vec2::new(bar.width() * f, bar.height())), CornerRadius::same(3), theme::GOLD);
                right = bar.right();
            }
            x = right.max(x + 150.0 * s) + 56.0 * s;
        }

        // Achievements, two columns.
        let area = Rect::from_min_max(Pos2::new(r.left() + 44.0 * s, play.bottom() + 34.0 * s), Pos2::new(r.right() - 44.0 * s, r.bottom() - 24.0 * s));
        let launcher = launchers::Launcher::of(g.source);
        let heading = if total > 0 { format!("ACHIEVEMENTS  \u{b7}  {got} OF {total}") } else { "ACHIEVEMENTS".to_string() };
        cp.text(area.min, Align2::LEFT_TOP, heading, FontId::proportional(16.0 * s), theme::text_muted());
        let list = Rect::from_min_max(area.min + Vec2::new(0.0, 34.0 * s), area.max);
        let note = match &info {
            None => Some("Loading achievements\u{2026}".to_string()),
            Some(i) if !i.supported && launcher == launchers::Launcher::Own => Some("Achievements aren't shown for games you added".into()),
            Some(i) if !i.supported => Some(format!("Achievements for {} games aren't shown yet", launcher.name())),
            Some(i) if i.achs.is_empty() && g.source == library::Source::Steam => {
                Some("No achievements found. Steam lists them here once the game has been run on this PC.".to_string())
            }
            Some(i) if i.achs.is_empty() => Some("This game has no achievements".to_string()),
            _ => None,
        };
        if let Some(n) = note {
            cp.text(list.min + Vec2::new(0.0, 10.0 * s), Align2::LEFT_TOP, n, FontId::proportional(24.0 * s), theme::text_soft());
            return;
        }
        let Some(info) = info else { return };
        let gap = 14.0 * s;
        let ih = 92.0 * s;
        let iw = (list.width() - gap) / 2.0;
        let sel_row = sel.saturating_sub(1) / 2;
        let visible = ((list.height() + gap) / (ih + gap)).floor().max(1.0) as usize;
        let first = if sel == 0 { 0 } else { sel_row.saturating_sub(visible.saturating_sub(1)) };
        let scroll = self.ctx.animate_value_m(Id::unique(("card-scroll", g.appid)), first as f32 * (ih + gap), 0.15);
        let lp = p.with_clip_rect(list.intersect(r));
        for (i, a) in info.achs.iter().enumerate() {
            let (row, col) = (i / 2, i % 2);
            let y = list.top() + row as f32 * (ih + gap) - scroll;
            if y > list.bottom() || y + ih < list.top() {
                continue;
            }
            let ar = Rect::from_min_size(Pos2::new(list.left() + col as f32 * (iw + gap), y), Vec2::new(iw, ih));
            let selected = sel == i + 1;
            self.ach_row(&lp, ar, g.appid, i, a, selected, s);
            if (self.m.hover(ar) || self.m.click(ar)) && list.contains(self.m.pos.unwrap_or_default()) {
                if let Some(c) = &mut self.card {
                    c.sel = i + 1;
                }
            }
        }
    }
}
