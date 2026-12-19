//! Surprise me and Ask the guide to pick (Find games): the pick shows as a
//! card shortcut at the bottom of the home screen, A opens the game's card.

use super::*;

pub(crate) struct Pick {
    pub appid: u32,
    pub reason: String,
    /// Waiting for the guide.
    request: Option<guide::Request>,
    reply: String,
    /// The games the guide was offered.
    pool: Vec<u32>,
    /// Reading play time and achievement counts (local files) before asking.
    gather: Option<std::sync::mpsc::Receiver<std::collections::HashMap<u32, pick::Brief>>>,
}

impl App {
    /// Installed games, not hidden, not the one running.
    fn pick_pool(&self) -> Vec<Game> {
        let running = self.running.load(Ordering::Relaxed);
        self.all_games.iter().filter(|g| g.installed && !self.hidden.contains(&g.appid) && g.appid != running).cloned().collect()
    }

    pub(crate) fn surprise_me(&mut self) {
        let pool = self.pick_pool();
        let now = system::unix_now();
        let skip = self.pick.as_ref().map(|p| p.appid);
        let Some(i) = pick::surprise(&pool, now, pick::roll(), skip) else {
            self.toast("No installed games to pick from".into());
            return;
        };
        let g = &pool[i];
        let reason = if g.last_played == 0 { "You haven't played it yet".to_string() } else { format!("You {}", pick::ago(g, now)) };
        self.pick = Some(Pick { appid: g.appid, reason, request: None, reply: String::new(), pool: Vec::new(), gather: None });
    }

    pub(crate) fn guide_ready(&mut self) -> bool {
        self.guide.ready()
    }

    pub(crate) fn guide_pick(&mut self) {
        let pool = self.pick_pool();
        if pool.is_empty() {
            self.toast("No installed games to pick from".into());
            return;
        }
        if self.guide.cfg.provider.is_none() || self.guide.cfg.model().is_none() {
            self.toast("Set up the AI guide in Settings first".into());
            return;
        }
        let ids: Vec<u32> = pool.iter().map(|g| g.appid).collect();
        if self.dry_run {
            // Test runs send nothing: a made-up reply for a game.
            let i = pick::surprise(&pool, system::unix_now(), pick::roll(), None).unwrap_or(0);
            let (tx, events) = std::sync::mpsc::channel();
            let _ = tx.send(guide::Event::Delta(format!("PICK: {}\nTest run: nothing was sent to the guide.", pool[i].name)));
            let _ = tx.send(guide::Event::Done);
            self.pick = Some(Pick { appid: 0, reason: String::new(), request: Some(guide::Request::from_events(events)), reply: String::new(), pool: ids, gather: None });
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let (ctx, games) = (self.ctx.clone(), pool);
        std::thread::spawn(move || {
            let _ = tx.send(games.iter().map(|g| (g.appid, achievements::brief(g))).collect());
            ctx.request_repaint();
        });
        self.pick = Some(Pick { appid: 0, reason: String::new(), request: None, reply: String::new(), pool: ids, gather: Some(rx) });
    }

    /// The play time and achievements are read: ask the guide.
    fn pick_ask(&mut self, brief: std::collections::HashMap<u32, pick::Brief>) {
        let (Some(provider), Some(model)) = (self.guide.cfg.provider, self.guide.cfg.model()) else { return };
        let Some(p) = &self.pick else { return };
        let pool: Vec<Game> = p.pool.iter().filter_map(|id| self.all_games.iter().find(|g| g.appid == *id).cloned()).collect();
        let Some(key) = (if provider.needs_key() { guide::key(provider) } else { Some(String::new()) }) else {
            self.pick = None;
            self.toast("Set up the AI guide in Settings first".into());
            return;
        };
        let ctx = self.ctx.clone();
        let q = guide::Question { provider, model, base: self.guide.cfg.local_url(), web: false, system: pick::SYSTEM.into(), past: Vec::new(), text: pick::prompt(&pool, system::unix_now(), 80, &brief), window: None };
        if let Some(p) = &mut self.pick {
            p.request = Some(guide::ask(q, key, move || ctx.request_repaint()));
        }
    }

    /// Each frame: the guide's answer, when it comes.
    pub(crate) fn pick_tick(&mut self) {
        let Some(p) = &mut self.pick else { return };
        if let Some(rx) = &p.gather {
            if let Ok(brief) = rx.try_recv() {
                p.gather = None;
                self.pick_ask(brief);
            }
            return;
        }
        let Some(p) = &mut self.pick else { return };
        let Some(r) = &p.request else { return };
        let mut over = None;
        while let Ok(e) = r.events.try_recv() {
            match e {
                guide::Event::Delta(d) => p.reply.push_str(&d),
                guide::Event::Done => over = Some(true),
                guide::Event::Failed(_) => over = Some(false),
                guide::Event::Status(_) => {}
            }
        }
        let Some(done) = over else { return };
        p.request = None;
        let pool: Vec<Game> = p.pool.iter().filter_map(|id| self.all_games.iter().find(|g| g.appid == *id).cloned()).collect();
        let parsed = if done { pick::parse(&p.reply, &pool) } else { None };
        let now = system::unix_now();
        match parsed {
            Some((i, reason)) => {
                p.appid = pool[i].appid;
                p.reason = if reason.is_empty() { "The guide's pick".into() } else { reason };
            }
            None => {
                // No usable answer: the plain pick instead.
                let i = pick::surprise(&pool, now, pick::roll(), None);
                match i {
                    Some(i) => {
                        p.appid = pool[i].appid;
                        p.reason = "The guide didn't answer, so a surprise pick".into();
                    }
                    None => self.pick = None,
                }
            }
        }
    }

    /// A / B on the pick banner: A opens the game's card.
    pub(crate) fn pick_nav(&mut self, n: Nav) -> bool {
        let Some(p) = &self.pick else { return false };
        let id = p.appid;
        match n {
            Nav::Back => self.pick = None,
            Nav::Accept if id != 0 => {
                self.pick = None;
                self.show_card_for(id);
            }
            _ => return false,
        }
        true
    }

    /// The card of a game that may not be in the row on screen.
    fn show_card_for(&mut self, id: u32) {
        if !self.games.iter().any(|g| g.appid == id) {
            self.find.search.clear();
            self.filter = None;
            self.fav_tab = false;
            self.missing_tab = false;
            self.list_tab = 0;
            self.games.clear();
            self.apply_filter();
        }
        if let Some(i) = self.games.iter().position(|g| g.appid == id) {
            self.sel = i;
            self.open_card();
        }
    }

    pub(crate) fn pick_frame(&self, p: &Painter, screen: Rect, s: f32) {
        let Some(pk) = &self.pick else { return };
        let (title, sub) = match self.all_games.iter().find(|g| g.appid == pk.appid) {
            Some(g) => (g.name.clone(), pk.reason.clone()),
            None => ("Picking\u{2026}".to_string(), "Asking the guide".to_string()),
        };
        let big = p.layout_no_wrap(title, FontId::new(32.0 * s, FontFamily::Name(BOLD.into())), Color32::WHITE);
        let small = p.layout(sub, FontId::proportional(22.0 * s), theme::text_soft(), 900.0 * s);
        let w = big.size().x.max(small.size().x).max(420.0 * s) + 64.0 * s;
        let h = big.size().y + small.size().y + 40.0 * s + if pk.appid != 0 { 34.0 * s } else { 0.0 };
        let r = Rect::from_center_size(Pos2::new(screen.center().x, screen.bottom() - 120.0 * s - h / 2.0), Vec2::new(w, h));
        let round = CornerRadius::same((22.0 * s) as u8);
        p.rect_filled(r, round, theme::RAISED_HI);
        p.rect_stroke(r, round, Stroke::new(1.5 * s, theme::fade(theme::accent(), 0.7)), StrokeKind::Inside);
        let mut y = r.top() + 20.0 * s;
        let (bh, sh) = (big.size().y, small.size().y);
        p.galley(Pos2::new(r.center().x - big.size().x / 2.0, y), big, Color32::WHITE);
        y += bh;
        p.galley(Pos2::new(r.center().x - small.size().x / 2.0, y), small, theme::text_soft());
        if pk.appid != 0 {
            y += sh + 8.0 * s;
            p.text(Pos2::new(r.center().x, y + 12.0 * s), Align2::CENTER_CENTER, "A  Open its card      B  Dismiss", FontId::proportional(20.0 * s), theme::accent());
        }
    }
}
