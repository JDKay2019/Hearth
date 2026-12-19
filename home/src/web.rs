//! Sign-in pages and the built-in browser: Steam and GOG sign-in, web pages, the entry box.

use super::*;

impl App {
    /// The Wi-Fi password box: centred over a dimmed screen.
    pub(crate) fn entry_frame(&mut self, ui: &mut egui::Ui, screen: Rect, s: f32) {
        let ctx = ui.ctx().clone();
        let p = ui.painter().clone();
        p.rect_filled(screen, CornerRadius::ZERO, Color32::from_rgba_premultiplied(0, 0, 0, 170));
        let panel = Rect::from_center_size(Pos2::new(screen.center().x, screen.top() + 300.0 * s), Vec2::new(820.0 * s, 230.0 * s));
        p.rect_filled(panel, theme::radius(16.0 * s), theme::SURFACE);
        p.rect_stroke(panel, theme::radius(16.0 * s), Stroke::new(1.0, theme::LINE), StrokeKind::Inside);
        let Some((net, text)) = &mut self.entry else { return };
        p.text(Pos2::new(panel.left() + 40.0 * s, panel.top() + 48.0 * s), Align2::LEFT_CENTER, format!("Password for {}", net.ssid), FontId::proportional(30.0 * s), Color32::WHITE);
        let field = Rect::from_min_size(Pos2::new(panel.left() + 40.0 * s, panel.top() + 88.0 * s), Vec2::new(panel.width() - 80.0 * s, 56.0 * s));
        let resp = ui.put(field, egui::TextEdit::singleline(text).password(true).font(FontId::proportional(28.0 * s)).align(egui::Align2::LEFT_CENTER));
        if !resp.has_focus() && !resp.lost_focus() {
            resp.request_focus();
        }
        p.text(Pos2::new(panel.left() + 40.0 * s, panel.bottom() - 40.0 * s), Align2::LEFT_CENTER, "RB Connect     B Cancel", FontId::proportional(22.0 * s), theme::text_muted());
        let mut done: Option<bool> = None;
        if resp.lost_focus() {
            done = Some(ctx.input(|i| i.key_pressed(egui::Key::Enter)));
        }
        if self.entry_osk && !osk::visible() {
            done = Some(false); // the keyboard was closed (B)
        }
        match done {
            Some(true) => {
                if let Some((net, pw)) = self.entry.take() {
                    self.quick.connect(net, Some(pw));
                }
                self.close_entry();
            }
            Some(false) => self.close_entry(),
            None => {}
        }
    }

    pub(crate) fn close_entry(&mut self) {
        self.entry = None;
        remote::TYPING.store(false, Ordering::Relaxed);
        osk::hide();
    }

    pub(crate) fn close_web(&mut self) {
        // Give keyboard focus back to our window before the page goes, or
        // nothing has it and the home screen stops reading the controller.
        if let Some(w) = &self.web {
            w.focus_bar();
        }
        self.web = None;
        self.want_web = false;
        self.address = None;
        remote::EMBEDDED.store(false, Ordering::Relaxed);
        osk::hide();
        remote::VIEWER.store(false, Ordering::Relaxed);
        self.web_file = None;
    }

    /// GOG's sign-in page in the built-in browser; signed in when it gets to its end.
    /// SteamCMD: fetch it if needed, then its own window to sign in.
    pub(crate) fn steam_sign_in(&mut self) {
        if self.dry_run {
            self.toast("Test run: would open SteamCMD's sign-in window".into());
            return;
        }
        if self.steam_rx.is_some() {
            return;
        }
        if library::steam_account().is_none() {
            self.toast("Sign in to Steam itself first".into());
            return;
        }
        self.menu = None;
        let (tx, rx) = std::sync::mpsc::channel();
        let c = self.ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(steamcmd::sign_in());
            c.request_repaint();
        });
        self.steam_rx = Some(rx);
        remote::expect_app();
        self.toast("Getting SteamCMD ready\u{2026} its sign-in window opens next: type your Steam password there".into());
    }

    /// A web page in the built-in browser.
    pub(crate) fn open_web(&mut self, url: String) {
        if !webview::available() {
            self.toast("This needs the built-in browser (WebView2)".into());
            return;
        }
        self.menu = None;
        self.web_url = Some(url);
        self.want_web = true;
    }

    /// A steam:// link, handed to the Steam client.
    pub(crate) fn open_steam_link(&mut self, link: &str, what: &str) {
        if self.dry_run {
            self.toast(format!("Test run: {what}"));
        } else if shell::open(link, None) {
            self.menu = None;
            remote::expect_app();
            self.toast(format!("{what}\u{2026}"));
        } else {
            self.toast("Steam isn't running".into());
        }
    }

    pub(crate) fn gog_sign_in(&mut self) {
        if !webview::available() {
            self.toast("Signing in to GOG needs the built-in browser (WebView2)".into());
            return;
        }
        self.menu = None;
        self.web_url = Some(gog::login_url());
        webview::watch(Some("https://embed.gog.com/on_login_success"));
        self.want_web = true;
        self.gog_login = true;
    }

    /// Every frame: GOG's sign-in, finished downloads, the owned list.
    pub(crate) fn gog_frame(&mut self, ctx: &egui::Context) {
        // Friends: load again every minute while their page is open.
        if self.menu.as_ref().is_some_and(|m| matches!(m.page, Page::Friends | Page::Friend)) {
            let c = ctx.clone();
            friends::refresh(false, move || c.request_repaint());
            ctx.request_repaint_after(Duration::from_secs(30));
        }
        if let Some((id, name, at)) = self.steam_asked.clone() {
            let installed = self.all_games.iter().any(|g| g.appid == id && g.installed);
            if installed || library::steam_download(id).is_some() {
                self.steam_asked = None;
            } else if at.elapsed() > Duration::from_secs(120) {
                self.steam_asked = None;
                self.toast(format!("Steam hasn't started {name} \u{00B7} Menu on its card \u{203A} Install with SteamCMD"));
            }
        }
        if !self.gog_started {
            self.gog_started = true;
            let c = ctx.clone();
            library::watch_steam_downloads(move || c.request_repaint());
            if gog::signed_in() {
                std::thread::spawn(gog::refresh_owned);
            }
        }
        if self.gog_login {
            if let Some(code) = webview::take_watched().or_else(|| self.web.as_ref().map(|w| w.url())).and_then(|u| gog::login_code(&u)) {
                webview::watch(None);
                self.gog_login = false;
                self.close_web();
                let (tx, rx) = std::sync::mpsc::channel();
                let c = ctx.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(gog::sign_in(&code));
                    c.request_repaint();
                });
                self.gog_rx = Some(rx);
                self.toast("Signing in to GOG\u{2026}".into());
            } else if self.web.is_none() && !self.want_web {
                self.gog_login = false;
                webview::watch(None);
            }
        }
        if let Some(r) = self.gog_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.gog_rx = None;
            match r {
                Ok(u) => {
                    self.toast(if u.is_empty() { "Signed in to GOG".into() } else { format!("Signed in to GOG as {u}") });
                    self.refresh();
                }
                Err(e) => self.toast(format!("GOG sign-in failed: {e}")),
            }
        }
        if let Some(r) = self.steam_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.steam_rx = None;
            match r {
                Ok(a) => self.toast(format!("SteamCMD signed in as {a}; A on a Steam game installs it")),
                Err(e) => self.toast(format!("Steam sign-in: {e}")),
            }
        }
        let mut steam_installed = false;
        for p in steamcmd::take_finished() {
            match &p.state {
                steamcmd::State::Done => {
                    steam_installed = true;
                    self.notify(format!("{} is installed \u{00B7} Steam restarts in the background to pick it up", p.name));
                }
                steamcmd::State::Failed(e) => self.toast(format!("{}: {e}", p.name)),
                _ => {}
            }
        }
        if steam_installed {
            self.steam_restart_due = true;
        }
        // Only while the home screen is in front: the session manager restarts Steam
        // only in Game Mode, and nobody is mid-game or on the desktop then.
        if self.steam_restart_due
            && self.running.load(Ordering::Relaxed) == 0
            && !steamcmd::any_active()
            && (self.dry_run || system::home_in_front())
        {
            self.steam_restart_due = false;
            if !system::restart_steam() && !self.dry_run {
                self.toast("Restart Steam to play what Hearth installed".into());
            }
        }
        let mut changed = gog::take_owned_changed();
        changed |= steam_installed;
        let steam_done = library::take_steam_done();
        if library::take_steam_started() {
            self.apply_filter();
        }
        changed |= !steam_done.is_empty();
        for p in gog::take_finished() {
            match &p.state {
                gog::State::Done => {
                    self.notify(format!("{} is installed", p.name));
                    changed = true;
                }
                gog::State::Failed(e) => self.toast(format!("{}: {e}", p.name)),
                _ => {}
            }
        }
        if changed {
            self.refresh();
            for id in steam_done {
                if let Some(g) = self.all_games.iter().find(|g| matches!(g.launch, library::Launch::Steam(x) if x == id) && g.installed && !g.needs_update) {
                    let name = g.name.clone();
                    self.notify(format!("{name} is ready to play"));
                }
            }
        }
        if self.menu.as_ref().is_some_and(|m| m.page == Page::Music) {
            let c = ctx.clone();
            media::watch(move || c.request_repaint());
        }
        // When Hearth's own downloads may run (a game plays, the night window), and the Downloads page.
        let sample = system::TEST_MODE.load(Ordering::Relaxed) && std::env::args().any(|a| a == "--dl-sample");
        let hold = if sample { Some(downloads::Hold::Playing) } else { downloads::hold_for(&self.settings.dl, downloads::minute_of_day(), self.running.load(Ordering::Relaxed) != 0) };
        if hold != downloads::hold() {
            system::log(&format!("downloads: {}", match hold { Some(downloads::Hold::Playing) => "held while a game runs", Some(downloads::Hold::Outside) => "held until the night window", None => "may run" }));
            downloads::set_hold(hold);
        }
        if self.menu.as_ref().is_some_and(|m| m.page == Page::Downloads) {
            self.settings.dl_rows = if sample { downloads::sample_rows() } else { downloads::rows(|id| self.all_games.iter().find(|g| matches!(g.launch, library::Launch::Steam(x) if x == id)).map_or(format!("Steam app {id}"), |g| g.name.clone())) };
            ctx.request_repaint_after(Duration::from_millis(500));
        }
        if self.menu.as_ref().is_some_and(|m| m.page == Page::Notifications) {
            self.settings.notif_rows = notifs::list();
            ctx.request_repaint_after(Duration::from_secs(20));
        }
        if gog::any_active() || steamcmd::any_active() {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }

    /// The built-in browser: a bar along the top, the page below it.
    pub(crate) fn browser_frame(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame) {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let s = screen.height() / 1080.0 * self.ui_scale;
        let bar_h = (64.0 * s).round();
        let ppp = ctx.pixels_per_point();
        let bounds = (
            (screen.left() * ppp) as i32,
            ((screen.top() + bar_h) * ppp) as i32,
            (screen.width() * ppp) as u32,
            ((screen.height() - bar_h) * ppp) as u32,
        );
        let zoom = self.ui_scale as f64;
        if self.want_web {
            self.want_web = false;
            let start = self.web_url.take().unwrap_or_else(|| webview::HOME_PAGE.to_string());
            match webview::Web::open(frame, bounds, zoom, &start) {
                Ok(w) => {
                    self.web = Some(w);
                    remote::EMBEDDED.store(true, Ordering::Relaxed);
                    system::pointer_to_centre();
                }
                Err(e) => {
                    system::log(&format!("webview: couldn't open ({e})"));
                    self.toast("Couldn't open the web browser".into());
                    return;
                }
            }
        }
        // Controller commands (remote.rs).
        for c in remote::take_browser_cmds() {
            let Some(w) = &self.web else { break };
            match c {
                remote::BrowserCmd::Back if self.address.is_some() => {
                    self.address = None;
                    osk::hide();
                    w.focus_page();
                }
                remote::BrowserCmd::Back => w.back(),
                remote::BrowserCmd::Forward => w.forward(),
                remote::BrowserCmd::Address => {
                    self.address = Some(String::new());
                    w.focus_bar();
                    osk::show();
                    // Only if it opened (it isn't started in test runs).
                    self.address_osk = osk::visible();
                }
                remote::BrowserCmd::Close => {
                    self.close_web();
                    return;
                }
            }
        }
        // The keyboard was closed (B) while typing an address: cancel it.
        if self.address.is_some() && self.address_osk && !osk::visible() {
            self.address = None;
            if let Some(w) = &self.web {
                w.focus_page();
            }
        }
        let Some(w) = &mut self.web else { return };
        w.update(bounds, zoom);

        let p = ui.painter().clone();
        let bar = Rect::from_min_size(screen.min, Vec2::new(screen.width(), bar_h));
        p.rect_filled(screen, CornerRadius::ZERO, splash::BG);
        p.rect_filled(bar, CornerRadius::ZERO, Color32::from_rgb(22, 24, 32));
        let hint = if remote::VIEWER.load(Ordering::Relaxed) {
            "A Click   Right stick Scroll   Y Keyboard   B Close"
        } else {
            "LB Back   RB Forward   Menu Address   Y Keyboard   View Close"
        };
        p.text(Pos2::new(bar.right() - 28.0 * s, bar.center().y), Align2::RIGHT_CENTER, hint, FontId::proportional(20.0 * s), theme::text_muted());
        let left = bar.left() + 28.0 * s;
        let field = Rect::from_min_max(Pos2::new(left, bar.top() + 10.0 * s), Pos2::new(bar.center().x + 120.0 * s, bar.bottom() - 10.0 * s));
        let mut go: Option<String> = None;
        let mut cancel = false;
        if let Some(text) = &mut self.address {
            let resp = ui.put(
                field,
                egui::TextEdit::singleline(text).font(FontId::proportional(24.0 * s)).hint_text("Search or type an address").align(egui::Align2::LEFT_CENTER),
            );
            if !resp.has_focus() && !resp.lost_focus() {
                resp.request_focus();
            }
            if resp.lost_focus() {
                if ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
                    go = Some(text.clone());
                } else {
                    cancel = true;
                }
            }
        } else {
            let title = w.title();
            let title = if remote::VIEWER.load(Ordering::Relaxed) { self.web_file.clone().unwrap_or(title) } else { title };
            let title = if title.is_empty() { "Loading\u{2026}".to_string() } else { title };
            p.text(Pos2::new(left, bar.center().y - 10.0 * s), Align2::LEFT_CENTER, title, FontId::proportional(22.0 * s), Color32::WHITE);
            p.text(Pos2::new(left, bar.center().y + 14.0 * s), Align2::LEFT_CENTER, w.url(), FontId::proportional(16.0 * s), theme::text_muted());
        }
        if let Some(t) = &go {
            w.go(t);
        }
        if go.is_some() || cancel {
            self.address = None;
            osk::hide();
            w.focus_page();
        }
        // Title and address change from page events: keep the bar current.
        ctx.request_repaint_after(Duration::from_millis(250));
    }
}
