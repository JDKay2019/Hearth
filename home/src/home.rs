//! Home screen parts: the top bar, Open now (switch and close), section tiles.

use super::*;
use crate::theme::Motion;

/// What's playing, in a line: title · artist · in app.
pub(crate) fn now_line(m: &media::Now) -> String {
    let mut parts: Vec<String> = [&m.title, &m.artist].into_iter().filter(|s| !s.is_empty()).cloned().collect();
    if !m.app.is_empty() {
        parts.push(format!("in {}", m.app));
    }
    parts.join(" \u{00B7} ")
}

impl App {
    pub(crate) fn has_games(&self, l: launchers::Launcher) -> bool {
        self.all_games.iter().any(|g| launchers::Launcher::of(g.source) == l)
    }

    /// The top bar's status icons, left to right (Bluetooth only with an adapter).
    pub(crate) fn top_icons(&self) -> Vec<TopIcon> {
        let mut v = vec![TopIcon::Network];
        if self.qs.bt_on.is_some() {
            v.push(TopIcon::Bluetooth);
        }
        v.push(TopIcon::Volume);
        if let Some(p) = padbat::lowest(&padbat::cached()) {
            v.push(TopIcon::Pad(p));
        }
        v
    }

    /// The clock, and the status icons beside it in one rounded control that
    /// opens Quick Settings (A when focused, or a click). The same on every view.
    pub(crate) fn status_bar(&mut self, ui: &egui::Ui, p: &Painter, screen: Rect, s: f32, focused: bool) {
        if self.status_at.elapsed() >= Duration::from_secs(2) {
            self.status_at = Instant::now();
            self.settings.volume = audio::volume();
            self.battery = system::battery();
        }
        let cy = (screen.top() + theme::BAR_Y * s).round();
        let (hh, mm) = system::clock();
        // Very narrow windows have no room for the clock beside the icons.
        let clock = if screen.width() / s < 960.0 {
            Rect::from_min_max(Pos2::new(screen.right() - theme::MARGIN * s + 24.0 * s, cy), Pos2::new(screen.right() - theme::MARGIN * s + 24.0 * s, cy))
        } else {
            p.text(Pos2::new(screen.right() - theme::MARGIN * s, cy), Align2::RIGHT_CENTER, format!("{hh:02}:{mm:02}"), FontId::proportional(34.0 * s), Color32::WHITE)
        };
        let icons = self.top_icons();
        let (ih, step) = ((24.0 * s).round(), 44.0 * s);
        let pct = self.battery.map(|(pct, _)| p.layout_no_wrap(format!("{pct}%"), FontId::proportional(20.0 * s), Color32::PLACEHOLDER));
        let pad = 22.0 * s;
        let width = icons.len() as f32 * step + pct.as_ref().map_or(0.0, |g| step + g.size().x + 6.0 * s) + pad * 2.0 - (step - ih);
        let pill = Rect::from_min_max(Pos2::new(clock.left() - 24.0 * s - width, cy - 28.0 * s), Pos2::new(clock.left() - 24.0 * s, cy + 28.0 * s));
        let round = theme::radius(28.0 * s);
        let lift = ui.ctx().animate_bool_m(Id::unique("status-focus"), focused, 0.12);
        p.rect_filled(pill, round, Color32::from_rgba_premultiplied(0, 0, 0, 110));
        p.rect_stroke(pill, round, Stroke::new(1.0 * s, Color32::from_white_alpha(32)), StrokeKind::Inside);
        if lift > 0.0 {
            p.rect_filled(pill.expand(2.0 * s * lift), round, theme::fade(Color32::from_gray(238), lift));
        }
        let ink = if focused { Color32::from_gray(20) } else { Color32::WHITE };
        let faint = if focused { Color32::from_black_alpha(70) } else { Color32::from_white_alpha(70) };
        let mut x = pill.left() + pad + ih / 2.0;
        for icon in &icons {
            let c = Pos2::new(x, cy);
            match icon {
                TopIcon::Network => match &self.qs.link {
                    Some(net::Link::Ethernet) => icons::ethernet(p, c, ih, ink),
                    Some(net::Link::Wifi(_)) => {
                        let sig = self.qs.networks.iter().find(|n| n.connected).map_or(100, |n| n.signal);
                        icons::wifi(p, c, ih, if sig > 66 { 3 } else if sig > 33 { 2 } else { 1 }, ink, faint, false);
                    }
                    _ => icons::wifi(p, c, ih, 0, ink, faint, true),
                },
                TopIcon::Bluetooth => icons::bluetooth(p, c, ih, if self.qs.bt_on == Some(true) { ink } else { faint }),
                TopIcon::Pad(b) => icons::pad_battery(p, c, ih, b, ink, faint),
                TopIcon::Volume => {
                    let (v, m) = self.settings.volume.unwrap_or((0.0, false));
                    icons::volume(p, c, ih, v, m, ink, faint);
                }
            }
            x += step;
        }
        if let (Some((pct, charging)), Some(g)) = (self.battery, pct) {
            icons::battery(p, Pos2::new(x, cy), ih, pct, charging, ink);
            let tx = if focused { Color32::from_gray(60) } else { theme::text_soft() };
            p.galley(Pos2::new(x + ih / 2.0 + 8.0 * s, cy - g.size().y / 2.0), g, tx);
        }
        if mouse_clicked(ui, pill, Id::unique("status-bar")) {
            self.open_page(Page::Quick);
        }
    }

    /// Open now's rows: the running game first, then the app windows, front to back.
    pub(crate) fn read_open_now(&mut self) {
        let running = self.running.load(Ordering::Relaxed);
        let gw = remote::GAME_WINDOW.load(Ordering::Relaxed);
        let gw = if gw != 0 && unsafe { windows_sys::Win32::UI::WindowsAndMessaging::IsWindow(gw as _) } != 0 { gw } else { 0 };
        let mut v = Vec::new();
        if running != 0 {
            let name = self.all_games.iter().find(|g| g.appid == running).map(|g| g.name.clone()).unwrap_or_else(|| "Your game".into());
            v.push(OpenWin { label: name, hwnd: gw, game: true, kind: "Playing".into() });
        }
        for w in shell::windows() {
            if running != 0 && w.hwnd == gw {
                continue;
            }
            let exe = w.exe.rsplit('\\').next().unwrap_or("").trim_end_matches(".exe").trim_end_matches(".EXE").to_string();
            let mut label = w.title.clone();
            if label.chars().count() > 34 {
                label = label.chars().take(33).collect::<String>() + "\u{2026}";
            }
            v.push(OpenWin { label, hwnd: w.hwnd, game: false, kind: exe });
        }
        self.settings.open_now = v;
        self.settings.open_pick = self.settings.open_pick.min(self.settings.open_now.len().saturating_sub(1));
    }

    /// Open now: back to the chosen game or app.
    pub(crate) fn open_switch(&mut self) {
        let Some(o) = self.settings.open_now.get(self.settings.open_pick).cloned() else { return };
        self.menu = None;
        if o.game {
            if self.overlay {
                return; // closing the overlay is going back to the game
            }
            self.resume_game();
            return;
        }
        if self.dry_run {
            self.toast(format!("Test run: would switch to {}", o.label));
            return;
        }
        self.overlay = false;
        remote::expect_app();
        shell::switch_to(o.hwnd);
    }

    /// Open now: close the chosen app (as its close button would) or game
    /// (ended after 10 s if it is still open).
    /// Steam seems to be syncing cloud saves: hold a sleep, shut down or game
    /// close back once (a toast says so); choosing it again within 20 s goes ahead.
    pub(crate) fn cloud_hold(&mut self, what: &str) -> bool {
        if self.dry_run || !cloud::should_warn(cloud::syncing(), self.cloud_warned.map(|t| t.elapsed())) {
            return false;
        }
        self.cloud_warned = Some(Instant::now());
        system::log(&format!("cloud: held back {what}; Steam seems to be syncing"));
        self.toast(format!("Steam seems to be syncing cloud saves. Choose {what} again to go ahead"));
        true
    }

    pub(crate) fn open_close(&mut self) {
        let Some(o) = self.settings.open_now.get(self.settings.open_pick).cloned() else { return };
        if self.dry_run {
            self.toast(format!("Test run: would close {}", o.label));
            self.menu = None;
            return;
        }
        if o.game {
            if o.hwnd == 0 {
                self.toast("Couldn't find the game's window".into());
                return;
            }
            if self.cloud_hold("close game") {
                return;
            }
            system::log(&format!("close game: {} (window {:#x})", o.label, o.hwnd));
            shell::end_game(o.hwnd, Duration::from_secs(10));
            self.menu = None;
            self.overlay = false;
        } else {
            shell::close_window(o.hwnd);
            self.sections.recheck_open();
            // Back to the list, which no longer has it (once it has closed).
            self.settings.open_now.retain(|x| x.hwnd != o.hwnd);
            self.menu = Some(Menu::at(Page::OpenNow, 0));
        }
        self.toast(format!("Closing {}", o.label));
    }

    /// A Media or Apps tile chosen: an app opens maximized, a service in the
    /// built-in browser, a folder in Files.
    pub(crate) fn open_tile(&mut self, t: sections::Tile) {
        match t {
            sections::Tile::App(a) => {
                let wins = shell::windows();
                if let Some(w) = shell::app_window(&a, &wins) {
                    if self.dry_run {
                        self.toast(format!("Test run: would switch to {}", a.name));
                    } else {
                        system::log(&format!("sections: {} is open; switching to it", a.name));
                        remote::expect_app();
                        shell::switch_to(w.hwnd);
                    }
                } else if self.dry_run {
                    self.toast(format!("Test run: would open {}", a.name));
                } else if shell::open
(&a.target(), None) {
                    remote::expect_app();
                    self.toast(format!("Opening {}\u{2026}", a.name));
                } else {
                    self.toast(format!("Couldn't open {}", a.name));
                }
            }
            sections::Tile::Web { url, .. } if url == sections::GOG_STORE => self.open_store(store::Shop::Gog),
            sections::Tile::Web { name, url, .. } => {
                if webview::available() {
                    self.web_url = Some(url);
                    self.want_web = true;
                } else if self.dry_run {
                    self.toast(format!("Test run: would open {name}"));
                } else if !shell::open(&url, None) {
                    self.toast(format!("Couldn't open {name}"));
                }
            }
            sections::Tile::Store { name, app, uri } => {
                // Steam, GOG and the Microsoft Store open Hearth's own store.
                let shop = match name.as_str() {
                    "Steam" => Some(store::Shop::Steam),
                    "GOG Galaxy" => Some(store::Shop::Gog),
                    "Microsoft Store" => Some(store::Shop::Microsoft),
                    _ => None,
                };
                if let Some(shop) = shop {
                    self.open_store(shop);
                    return;
                }
                let target = if uri.is_empty() { app.target() } else { uri };
                if self.dry_run {
                    self.toast(format!("Test run: would open {name}"));
                } else if shell::open(&target, None) {
                    remote::expect_app();
                    self.toast(format!("Opening {name}\u{2026}"));
                } else {
                    self.toast(format!("Couldn't open {name}"));
                }
            }
            sections::Tile::Folder { path, .. } => {
                self.open_files();
                if let Some(f) = &mut self.files {
                    f.go(path);
                }
            }
        }
    }
}
