//! Launching and resuming games: launch, resume, the Resume card and its live picture, launch animations.

use super::*;

impl App {
    /// The running game's folder, to find its window: a Steam game's comes from
    /// its app manifest (its Game has none), looked up once per game.
    pub(crate) fn running_dir(&mut self) -> Option<std::path::PathBuf> {
        let running = self.running.load(Ordering::Relaxed);
        if running == 0 {
            return None;
        }
        if let Some((id, d)) = &self.run_dir {
            if *id == running {
                return d.clone();
            }
        }
        let dir = self.all_games.iter().find(|g| g.appid == running).and_then(|g| match g.launch {
            library::Launch::Steam(id) => library::steam_game_dir(id),
            _ => g.dir.clone(),
        });
        let dir = dir.filter(|d| !launchers::is_launcher_dir(d, &launchers::launcher_dirs()));
        self.run_dir = Some((running, dir.clone()));
        dir
    }

    /// Back to the running game: the window the Xbox button left, else one from
    /// the game's folder. It is never started again from here: asking the launcher
    /// for a game that is closing or still loading gave a second copy of it.
    pub(crate) fn resume_game(&mut self) -> bool {
        let running = self.running.load(Ordering::Relaxed);
        if running == 0 {
            return false;
        }
        let name = self.all_games.iter().find(|g| g.appid == running).map(|g| g.name.clone()).unwrap_or_else(|| "your game".into());
        if self.dry_run {
            self.toast(format!("Dry run: would resume {name}"));
            return true;
        }
        // The live picture goes before the game is back in front.
        self.live.hide();
        let dir = self.running_dir();
        let left = remote::GAME_WINDOW.load(Ordering::Relaxed);
        let alive = left != 0 && unsafe { windows_sys::Win32::UI::WindowsAndMessaging::IsWindow(left as _) } != 0;
        match if alive { Some(left) } else { live::game_window(dir.as_deref(), 0) } {
            Some(w) => {
                system::log(&format!("resume: {name}, window {w:#x}"));
                shell::switch_to(w);
            }
            None => {
                system::log(&format!("resume: {name} has no window (closing or still loading)"));
                self.toast(format!("{name} has no window yet \u{2013} it may be closing or still loading"));
            }
        }
        true
    }

    /// A PNG of the running game (see screenshot.rs).
    pub(crate) fn screenshot(&mut self, delay: Duration) {
        let running = self.running.load(Ordering::Relaxed);
        if running == 0 {
            return;
        }
        let game = self.all_games.iter().find(|g| g.appid == running);
        let name = game.map_or_else(|| "Your game".to_string(), |g| g.name.clone());
        if self.dry_run {
            self.toast(format!("Test run: would take a screenshot of {name}"));
            return;
        }
        let dir = self.running_dir();
        let window = live::game_window(dir.as_deref(), remote::GAME_WINDOW.load(Ordering::Relaxed));
        screenshot::take(window.unwrap_or(0), name, delay);
    }

    pub(crate) fn launch_selected(&mut self) {
        let Some(g) = self.games.get(self.sel).cloned() else {
            // An empty launcher tab: open the launcher itself.
            if let Some(l) = self.filter {
                if l.open() {
                    self.toast(format!("Opening {}…", l.app_name()));
                } else if self.dry_run {
                    self.toast(format!("Dry run: would open {}", l.app_name()));
                }
            }
            return;
        };
        if g.appid == self.running.load(Ordering::Relaxed) && self.resume_game() {
            return;
        }
        if let (false, library::Launch::Gog { id, .. }) = (g.installed, &g.launch) {
            if gog::signed_in() {
                if gog::status(id).is_some() {
                    self.settings.gog_pick = Some((id.clone(), g.name.clone()));
                    self.menu = Some(Menu::at(Page::GogDownload, 0));
                } else if self.dry_run {
                    self.toast(format!("Test run: would install {} to {}", g.name, gog::library_root().display()));
                } else {
                    gog::install(id, &g.name);
                    self.toast(format!("Installing {} to {}", g.name, gog::library_root().display()));
                }
                return;
            }
        }
        if let (false, library::Launch::Steam(id)) = (g.installed, &g.launch) {
            let id = *id;
            // Steam installs it; SteamCMD is the fail-safe: chosen in Settings, carrying on
            // with its own unfinished download, or when Steam isn't running.
            let steamcmd = steamcmd::installs_here() || steamcmd::status(id).is_some() || (!self.dry_run && !system::process_running("steam.exe"));
            if steamcmd && library::steam_download(id).is_none() {
                self.steamcmd_install(id, &g.name);
                return;
            }
            if !self.dry_run {
                self.steam_asked = Some((id, g.name.clone(), Instant::now()));
            }
        }
        if !g.installed {
            let app = launchers::Launcher::of(g.source).app_name();
            if self.dry_run {
                self.toast(format!("Dry run: would ask {app} to install {}", g.name));
            } else if launchers::install(&g) {
                // Its install window gets the controller pointer, like an app.
                remote::expect_app();
                self.toast(format!("Opening {app} to install {}\u{2026}", g.name));
            } else {
                self.toast(format!("Couldn't reach {app}"));
            }
            return;
        }
        self.start_fx(&g, false);
        self.start_watch(&g);
        let prof = profiles::get(g.appid);
        if self.dry_run {
            self.toast(format!("Dry run: would start {}{}", g.name, if prof.is_empty() { "" } else { " with its game settings" }));
            return;
        }
        // Its own settings first: the driver reads them as the game starts.
        let changed = profiles::apply(&self.amd, &prof);
        if changed > 0 {
            self.profile_on = Some((g.appid, Instant::now(), false));
            // A new screen mode: the home screen refits to it.
            if prof.res.is_some() || prof.hz.is_some() {
                self.refit = 2;
            }
        }
        if launchers::launch(&g) {
            self.toast(if changed > 0 { format!("Starting {} with its game settings…", g.name) } else { format!("Starting {}…", g.name) });
            if matches!(g.launch, library::Launch::Steam(_) | library::Launch::SteamShortcut { .. }) {
                shell::hide_steam_launching();
            }
            if let (true, Some(dir)) = (g.source != library::Source::Steam, g.dir.clone()) {
                // Never a launcher's folder: it stays open after the game ends.
                if launchers::is_launcher_dir(&dir, &launchers::launcher_dirs()) {
                    system::log(&format!("game-watch: not watching {}, a launcher's folder", dir.display()));
                } else {
                    system::watch_folder_game(dir, g.appid, self.running.clone(), self.ctx.clone());
                }
            }
        } else {
            self.launch_fx = None;
            self.launch_watch = None;
            // Nothing started: its settings go back now, not after the wait.
            if profiles::pending().is_some() && profiles::restore(&self.amd) {
                self.profile_on = None;
                self.refit = 2;
            }
            self.toast(format!("Couldn't reach {}", launchers::Launcher::of(g.source).app_name()));
        }
    }

    /// The Resume card beside the running game's logo: a live picture of the
    /// game (filled in by live_tick), "Resume" and how long it has been played.
    /// Returns the picture's box.
    pub(crate) fn resume_card(&mut self, ui: &egui::Ui, p: &Painter, g: &Game, screen: Rect, s: f32) -> Rect {
        let pic = Rect::from_min_size(Pos2::new(screen.left() + theme::MARGIN * s + 700.0 * s, screen.top() + 130.0 * s), Vec2::new(512.0 * s, 288.0 * s));
        let frame = pic.expand(4.0 * s);
        p.rect_filled(frame.translate(Vec2::new(0.0, 10.0 * s)).expand(6.0 * s), 18.0 * s, Color32::from_black_alpha(90));
        p.rect_filled(frame, 14.0 * s, theme::accent());
        // Under the live picture (and instead of it when there is none): the game's art.
        let inner = pic;
        p.rect_filled(inner, 10.0 * s, Color32::from_rgb(14, 15, 20));
        let tex = self.art.get(g.appid, Kind::Hero, g.hero.as_ref()).or_else(|| self.art.get(g.appid, Kind::Header, g.header.as_ref()));
        if let Some(t) = tex {
            image_cover(p, &t, inner, Color32::from_gray(150));
        }
        // Beside it: Resume, and the play time.
        let x = frame.right() + 32.0 * s;
        let y = frame.top() + 40.0 * s;
        let resume = p.text(Pos2::new(x, y), Align2::LEFT_CENTER, "Resume", FontId::new(44.0 * s, FontFamily::Name(BOLD.into())), Color32::WHITE);
        let name = files::fit(p, &g.name, &FontId::proportional(24.0 * s), screen.right() - x - theme::MARGIN * s);
        let named = p.text(Pos2::new(x, resume.bottom() + 20.0 * s), Align2::LEFT_CENTER, name, FontId::proportional(24.0 * s), theme::text_soft());
        let played = self.play_since.filter(|(id, _)| *id == g.appid).map(|(_, at)| live::play_time(at.elapsed()));
        let mut yy = named.bottom() + 36.0 * s;
        if let Some(t) = played {
            p.text(Pos2::new(x, yy), Align2::LEFT_CENTER, "Playing for", FontId::proportional(22.0 * s), theme::text_muted());
            yy += 34.0 * s;
            p.text(Pos2::new(x, yy), Align2::LEFT_CENTER, t, FontId::new(32.0 * s, FontFamily::Name(BOLD.into())), Color32::WHITE);
            yy += 48.0 * s;
        }
        p.text(Pos2::new(x, yy), Align2::LEFT_CENTER, "Select the game to resume", FontId::proportional(20.0 * s), theme::text_muted());
        // The minute changes the play time.
        self.ctx.request_repaint_after(Duration::from_secs(60 - system::unix_now() % 60));
        if !self.ghost && mouse_clicked(ui, frame.union(resume), Id::unique("resume-card")) {
            self.resume_game();
        }
        pic
    }

    /// Show or hide the live picture for this frame.
    pub(crate) fn live_tick(&mut self, ctx: &egui::Context) {
        let clear = self.view == View::Home
            && self.menu.is_none()
            && self.card.is_none()
            && self.prompt.is_none()
            && self.web.is_none()
            && self.viewer.is_none()
            && self.chat_view.is_none()
            && self.entry.is_none()
            && !self.overlay
            && self.launch_fx.is_none()
            && self.splash_done
            && self.live_on;
        // Only while the home screen is really in front: a live picture makes
        // Windows draw the game through the desktop compositor instead of
        // handing its frames straight to the screen, which can change how a
        // full-screen game is shown (it looked zoomed in at 4K). So it goes
        // as soon as the game (or anything else) is in front again.
        let focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
        let Some(r) = self.live_rect.filter(|_| clear && focused) else {
            self.live.hide();
            return;
        };
        if !front::ours_in_front() {
            self.live.hide();
            // A game on top without the focus: look again in a moment.
            ctx.request_repaint_after(Duration::from_secs(1));
            return;
        }
        let dir = self.running_dir();
        let Some(w) = self.live.window(dir.as_deref(), remote::GAME_WINDOW.load(Ordering::Relaxed)) else {
            self.live.hide();
            return;
        };
        let k = ctx.pixels_per_point();
        let px = [(r.left() * k).round() as i32, (r.top() * k).round() as i32, (r.right() * k).round() as i32, (r.bottom() * k).round() as i32];
        self.live.show(w, px);
        // Look for the window again in a second (it may appear later).
        ctx.request_repaint_after(Duration::from_secs(1));
    }

    /// Rest while a game is in front: after REST_AFTER the pictures and the
    /// hidden chat page is slimmed and background checks pause, until the home
    /// screen is back. The in-game menu alone doesn't end the rest.
    pub(crate) fn rest_tick(&mut self, ctx: &egui::Context) -> bool {
        const REST_AFTER: Duration = Duration::from_secs(10);
        let focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
        // Not while a game is still starting: a launcher in front isn't the game.
        let starting = self.launch_watch.as_ref().is_some_and(|w| w.launching());
        let away = self.running.load(Ordering::Relaxed) != 0 && !focused && self.splash_done && !self.chat_signin && !starting;
        let was = system::RESTING.load(Ordering::Relaxed);
        if !away {
            self.away_since = None;
            if was {
                system::RESTING.store(false, Ordering::Relaxed);
                self.chat_memory(false);
                system::log("rest: over");
            }
            return false;
        }
        let since = *self.away_since.get_or_insert_with(Instant::now);
        if was {
            // The in-game menu has chat in it: full speed while it is open.
            self.chat_memory(!self.overlay);
            return true;
        }
        if since.elapsed() < REST_AFTER {
            ctx.request_repaint_after(REST_AFTER - since.elapsed());
            return false;
        }
        system::RESTING.store(true, Ordering::Relaxed);
        self.live.hide();
        self.launch_fx = None;
        self.art.clear();
        self.chat_memory(!self.overlay);
        // Once the textures are gone (next frame), the pages can go too.
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(2));
            system::trim_memory();
        });
        ctx.request_repaint();
        system::log("rest: a game is in front");
        true
    }

    /// The hidden chat page stays connected behind a game (closing it broke
    /// chat in the in-game menu); it is only asked to keep less in memory.
    fn chat_memory(&self, low: bool) {
        if let Some(e) = &self.chat_engine {
            e.set_low_memory(low);
        }
    }

    /// Start the launch animation for `g` (a preview from Settings plays even when off).
    pub(crate) fn start_fx(&mut self, g: &Game, preview: bool) {
        let style = self.launch_style;
        if style == 0 && !preview {
            return;
        }
        let screen = self.ctx.content_rect();
        let from = if self.sel_rect.is_positive() { self.sel_rect } else { Rect::from_center_size(screen.center(), Vec2::splat(10.0)) };
        self.launch_fx = Some(launchfx::Fx { style: if style == 0 { 1 } else { style }, appid: g.appid, name: g.name.clone(), from, start: Instant::now(), preview, frames: 0 });
        system::log(&format!("launch animation: {}{}", launchfx::STYLES[style as usize], if preview { " (preview)" } else { "" }));
        self.ctx.request_repaint();
    }

    /// Watch a game start (launchwatch.rs): its folder, to know its window.
    fn start_watch(&mut self, g: &Game) {
        let dir = match g.launch {
            library::Launch::Steam(id) => library::steam_game_dir(id),
            _ => g.dir.clone(),
        };
        system::log(&format!("launch: {}, watching for its window{}", g.name, dir.as_ref().map(|d| format!(" from {}", d.display())).unwrap_or_default()));
        let mut w = launchwatch::Watch::new(g.name.clone(), dir, Instant::now());
        w.launcher_dirs = launchers::launcher_dirs();
        self.launch_watch = Some(w);
    }

    /// The launch animation ends (`why` for the log).
    fn end_fx(&mut self, why: &str) {
        if let Some(fx) = self.launch_fx.take().filter(|fx| !fx.preview) {
            system::log(&format!("launch animation: over after {:.1} s, {} frames, {why}", fx.secs(), fx.frames));
        }
    }

    /// While a game starts: end the animation once the game is up, and bring
    /// its window to the front if the home screen got the front instead.
    pub(crate) fn launch_tick(&mut self, ctx: &egui::Context) {
        let Some(w) = self.launch_watch.as_mut() else { return };
        if self.overlay {
            // The in-game menu is open: the player is in charge now.
            self.launch_watch = None;
            return;
        }
        let now = Instant::now();
        if now < w.next {
            ctx.request_repaint_after(w.next - now);
            return;
        }
        w.next = now + launchwatch::EVERY;
        ctx.request_repaint_after(launchwatch::EVERY);
        let look = launchwatch::look(w.dir.as_deref(), &w.launcher_dirs);
        let (name, secs) = (w.name.clone(), w.start.elapsed().as_secs_f32());
        match w.step(now, &look) {
            launchwatch::Step::Wait => {}
            launchwatch::Step::Up(why) => {
                system::log(&format!("launch: {name} is up after {secs:.1} s ({why})"));
                if let (false, Some(g)) = (self.dry_run, look.game_window) {
                    // Resume and the live picture find it by this when the folder is unknown.
                    remote::GAME_WINDOW.store(g, Ordering::Relaxed);
                }
                self.end_fx(why);
            }
            launchwatch::Step::Front(h) => {
                let what = if look.ours { "the home screen" } else { "the desktop" };
                if self.dry_run {
                    system::log(&format!("launch: dry run: would bring {name}'s window {h:#x} in front of {what}"));
                } else {
                    system::log(&format!("launch: {name}'s window {h:#x} was behind {what}; brought to the front"));
                    remote::GAME_WINDOW.store(h, Ordering::Relaxed);
                    self.live.hide();
                    shell::switch_to(h);
                }
            }
            launchwatch::Step::Over(why) => {
                system::log(&format!("launch: stopped watching {name} after {secs:.1} s ({why})"));
                self.end_fx(why);
                self.launch_watch = None;
            }
        }
    }

    /// Draw the launch animation over everything (launch_tick ends it when the game is up).
    pub(crate) fn fx_tick(&mut self, ctx: &egui::Context) {
        let Some(fx) = self.launch_fx.as_mut() else { return };
        if fx.expired() {
            self.end_fx("timed out");
            return;
        }
        fx.frames += 1;
        let fx = &*fx;
        let screen = ctx.content_rect();
        let s = layout_scale(screen, self.ui_scale);
        let g = self.all_games.iter().find(|g| g.appid == fx.appid).cloned();
        let (hero, cover, logo) = match &g {
            Some(g) => (
                self.art.get(g.appid, Kind::Hero, g.hero.as_ref()),
                self.art.get(g.appid, Kind::Cover, g.cover.as_ref()),
                self.art.get(g.appid, Kind::Logo, g.logo.as_ref()),
            ),
            None => (None, None, None),
        };
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::unique("launch-fx")));
        let fx = self.launch_fx.as_ref().unwrap();
        launchfx::draw(&p, screen, s, fx, hero.as_ref(), cover.as_ref(), logo.as_ref(), theme::accent());
        ctx.request_repaint();
    }
}
