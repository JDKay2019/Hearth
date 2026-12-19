//! The App's side of collections, smart lists, the Play time page and the
//! play log (the pure parts are in lists.rs).

use super::*;

/// `--lists-sample` in a test run: made-up collections, facts and sessions.
fn sample() -> bool {
    system::TEST_MODE.load(Ordering::Relaxed) && std::env::args().any(|a| a == "--lists-sample")
}

impl App {
    /// Look for sizes, controller support and play time in the background.
    pub(crate) fn scan_facts(&mut self) {
        if sample() {
            lists::sample_facts(&self.all_games);
            if self.collections.is_empty() {
                let ids: Vec<u32> = self.all_games.iter().map(|g| g.appid).collect();
                self.collections = vec![
                    lists::Collection { name: "Couch co-op".into(), ids: ids.iter().copied().take(3).collect() },
                    lists::Collection { name: "Weekend".into(), ids: ids.iter().copied().skip(2).take(4).collect() },
                    lists::Collection { name: "Not yet".into(), ids: Vec::new() },
                ];
            }
            return;
        }
        let busy = self.running.load(Ordering::Relaxed) != 0 || self.dry_run;
        lists::scan(&self.all_games, busy, self.ctx.clone());
    }

    fn save_cols(&self) {
        if !self.dry_run {
            lists::save(&self.collections);
        }
    }

    /// The rows of the Lists, Collections and Play time pages.
    pub(crate) fn refresh_list_pages(&mut self) {
        let (facts, now) = (lists::facts(), system::unix_now());
        let count = |id: lists::ListId| self.all_games.iter().filter(|g| !self.hidden.contains(&g.appid) && lists::member(id, g, &self.collections, now, &facts)).count();
        let mut rows: Vec<(String, usize, bool, lists::ListId)> = lists::Smart::ALL.iter().map(|s| (s.name().to_string(), count(s.id()), true, s.id())).collect();
        rows.extend(self.collections.iter().enumerate().map(|(i, c)| (c.name.clone(), count(lists::Collection::id(i)), false, lists::Collection::id(i))));
        self.settings.list_rows = rows;
        let game = self.settings.game_pick;
        self.settings.col_rows = self.collections.iter().map(|c| (c.name.clone(), c.ids.contains(&game))).collect();
        if self.menu.as_ref().is_some_and(|m| m.page == Page::PlayTime) {
            let log = if sample() { self.sample_log(now) } else { lists::read_log() };
            let top = lists::overall_top(&self.all_games, &facts, 5);
            self.settings.stat_rows = lists::stat_rows(&lists::stats(&log, now), &top, now);
        }
    }

    fn sample_log(&self, now: u64) -> Vec<lists::Session> {
        let names: Vec<&Game> = self.all_games.iter().take(4).collect();
        let mut v = Vec::new();
        for (i, g) in names.iter().enumerate() {
            for k in 0..3u64 {
                v.push(lists::Session { start: now - (i as u64 * 2 + k * 3 + 1) * 86_400 / 2, secs: 1800 + (i as u64 + 1) * 1500 + k * 900, appid: g.appid, name: g.name.clone() });
            }
        }
        v
    }

    /// Show a list as the home screen's row.
    fn open_list(&mut self, id: lists::ListId, games: usize) {
        if self.find.searching() {
            self.clear_search();
        }
        self.list_tab = id;
        self.recent_tab = false;
        self.fav_tab = false;
        self.missing_tab = false;
        self.filter = None;
        self.games.clear();
        self.sel = 0;
        self.apply_filter();
        self.menu = None;
        if games == 0 {
            self.toast(if lists::Smart::of(id).is_some() { "Nothing in this list yet".into() } else { "Empty: add games from a game's Options \u{203A} Collections".into() });
        }
    }

    /// Make a collection (and put the game in it, if it was made for one).
    pub(crate) fn new_collection(&mut self, name: &str, game: u32) {
        let Some(i) = lists::add(&mut self.collections, name) else { return };
        if game != 0 && !self.collections[i].ids.contains(&game) {
            self.collections[i].ids.push(game);
        }
        self.save_cols();
        self.apply_filter();
        let n = self.collections[i].name.clone();
        self.toast(if game != 0 { format!("Added to {n}") } else { format!("Collection {n} made") });
    }

    pub(crate) fn list_action(&mut self, a: Action) {
        match a {
            Action::ListOpen(i) => {
                if let Some(r) = self.settings.list_rows.get(i as usize).cloned() {
                    self.open_list(r.3, r.1);
                }
            }
            Action::ListNew => {
                self.menu = None;
                self.open_prompt(PromptKind::NewCollection(0), String::new());
            }
            Action::ListDel(i) => {
                let Some(r) = self.settings.list_rows.get(i as usize).cloned() else { return };
                let idx = r.3 as usize - 1;
                if idx < self.collections.len() {
                    let name = self.collections.remove(idx).name;
                    if self.list_tab != 0 {
                        self.list_tab = 0;
                        self.recent_tab = true;
                    }
                    self.row_sel.clear();
                    self.save_cols();
                    self.apply_filter();
                    self.refresh_list_pages();
                    self.menu = Some(Menu::at(Page::ListDelete, 0));
                    self.toast(format!("{name} deleted (the games stay)"));
                }
            }
            Action::ColToggle(i) => {
                let id = self.settings.game_pick;
                let was = self.collections.get(i as usize).is_some_and(|c| c.ids.contains(&id));
                lists::toggle(&mut self.collections, i as usize, id);
                self.save_cols();
                let name = self.collections.get(i as usize).map(|c| c.name.clone()).unwrap_or_default();
                self.toast(if was { format!("Taken out of {name}") } else { format!("Added to {name}") });
                self.refresh_list_pages();
                self.apply_filter();
            }
            Action::ColNew => {
                let id = self.settings.game_pick;
                self.menu = None;
                self.card_last = self.card.take();
                self.open_prompt(PromptKind::NewCollection(id), String::new());
            }
            Action::GameShots => {
                let id = self.settings.game_pick;
                let Some(g) = self.all_games.iter().find(|g| g.appid == id).cloned() else { return };
                self.menu = None;
                self.card_last = self.card.take();
                self.open_files();
                if let Some(f) = &mut self.files {
                    f.go(screenshot::folder(&g.name));
                }
            }
            _ => {}
        }
    }

    /// A game ended after `played`: one line in the play log (Hearth's own count, from now on).
    pub(crate) fn log_session(&mut self, appid: u32, played: Duration) {
        if self.dry_run || played.as_secs() < 60 {
            return;
        }
        let name = self.all_games.iter().find(|g| g.appid == appid).map(|g| g.name.clone()).unwrap_or_default();
        let start = system::unix_now().saturating_sub(played.as_secs());
        lists::log_session(&lists::Session { start, secs: played.as_secs(), appid, name });
    }

    /// How many screenshots Hearth took of this game.
    pub(crate) fn shot_count(g: &Game) -> usize {
        std::fs::read_dir(screenshot::folder(&g.name)).map(|rd| rd.flatten().filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("png"))).count()).unwrap_or(0)
    }
}
